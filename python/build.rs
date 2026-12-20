use proc_macro2::TokenTree;
use quote::ToTokens;
use std::{env, fmt::Write, fs, path::PathBuf};
use syn::{
    Attribute, Ident, Item, LitInt, Token, Type,
    parse::{ParseStream, Parser},
};

fn annotation(ty: &str) -> String {
    match ty {
        "i8" | "i16" | "i32" | "u8" | "u32" | "DatabaseVersion" => "int".into(),
        "f64" => "float".into(),
        "DbStr" => "bytes".into(),
        "UnknownChunks" => "list[UnknownChunk]".into(),
        "EventCommandList" => "list[EventCommand]".into(),
        "MoveCommandList" => "list[MoveCommand]".into(),
        "StrList" => "list[bytes]".into(),
        _ if ty.starts_with("Packed<") => "array".into(),
        _ if ty.contains('<') => format!(
            "list[{}]",
            annotation(ty.split_once('<').unwrap().1.trim_end_matches('>'))
        ),
        _ => ty.into(),
    }
}

#[derive(Default)]
struct Schema {
    python: String,
    rust: String,
    fields: String,
    records: String,
    names: Vec<String>,
}

impl Schema {
    fn register(&mut self, name: &str, ty: &str) {
        writeln!(self.fields, "{name:?} => field::<{ty}>(args),").unwrap();
    }

    fn model(&mut self, name: &str, ty: &str, base: &str, fields: &[(String, String)], ids: &[String]) {
        self.names.push(name.to_owned());
        let py = &mut self.python;
        writeln!(py, "\n\nclass {name}({base}):").unwrap();
        let names = fields
            .iter()
            .map(|(key, _)| key.trim_start_matches("r#"))
            .collect::<Vec<_>>();
        writeln!(
            py,
            "    __slots__ = ({})",
            names
                .iter()
                .map(|key| format!("'{key}',"))
                .collect::<Vec<_>>()
                .join(" ")
        )
        .unwrap();
        for (key, (_, kind)) in names.iter().zip(fields) {
            writeln!(py, "    {key}: {}", annotation(kind)).unwrap();
        }
        if !ids.is_empty() {
            writeln!(py, "    _ids = {{{}}}", ids.join(", ")).unwrap();
        }
        match name {
            "Actor" => py.push_str(
                "\n    def setup(self, engine):\n        updated = Context(engine)._codec('Actor', \
                 'setup', self)\n        self.final_level = updated.final_level\n        self.exp_base = \
                 updated.exp_base\n        self.exp_inflation = updated.exp_inflation\n        for key in \
                 self.parameters.__slots__:\n            getattr(self.parameters, key)[:] = \
                 getattr(updated.parameters, key)\n",
            ),
            "Database" => py.push_str(
                "\n    def setup(self, engine=None):\n        engine = self.engine if engine is \
                 None else engine\n        for actor in self.actors:\n            \
                 actor.setup(engine)\n\n    @property\n    def engine(self):\n        return \
                 Engine.from_ldb_id(self.system.ldb_id)\n",
            ),
            "Equipment" => py.push_str("    SIZE = _native.EQUIPMENT_SIZE\n"),
            _ => {}
        }
        let check = match name {
            "Parameters" => "check check_parameters,",
            "EventCommand" => "check check_event_command,",
            "MoveCommand" => "check check_move_command,",
            _ => "",
        };
        writeln!(self.rust, "model!({name}, {ty}, {check} {{").unwrap();
        for ((key, _), attr) in fields.iter().zip(names) {
            writeln!(self.rust, "{key} => {attr:?},").unwrap();
        }
        self.rust.push_str("});\n");
    }

    fn declaration(&mut self, kind: &str, input: ParseStream<'_>) -> syn::Result<()> {
        input.call(Attribute::parse_outer)?;
        input.parse::<Token![pub]>()?;
        input.parse::<Token![struct]>()?;
        let mut name = input.parse::<Ident>()?.to_string();
        if kind == "lcf_enum" && name == "BattlerAnimationPose" {
            name.push_str("Enum");
        }
        let generics = input.parse::<syn::Generics>()?;
        let ty = if generics.params.is_empty() {
            name.clone()
        } else {
            format!("{name}<'_>")
        };
        let indexed = input.parse::<Option<Ident>>()?.is_some();
        let body;
        syn::braced!(body in input);
        if kind != "lcf_struct" {
            self.register(&name, &ty);
        }
        let mut fields = Vec::new();
        let mut ids = Vec::new();
        if indexed {
            fields.push(("id".into(), "i32".into()));
            writeln!(
                self.fields,
                "\"List<{name}>\" if op == \"inline\" => inline::<{ty}>(args),"
            )
            .unwrap();
            self.register(&format!("List<{name}>"), &format!("List<{ty}>"));
        }
        if kind == "lcf_enum" {
            self.names.push(name.clone());
            writeln!(self.python, "\n\nclass {name}(OpenEnum):").unwrap();
            writeln!(self.rust, "integer!({name});").unwrap();
        }
        while !body.is_empty() {
            body.call(Attribute::parse_outer)?;
            let id = if kind == "lcf_struct" {
                Some(body.parse::<LitInt>()?)
            } else {
                None
            };
            let key = body.parse::<Ident>()?.to_string();
            match kind {
                "lcf_enum" => {
                    body.parse::<Token![=]>()?;
                    let value = body.parse::<syn::Expr>()?.into_token_stream();
                    writeln!(self.python, "    {key} = {value}").unwrap();
                }
                "lcf_flags" => {
                    body.parse::<Option<Ident>>()?;
                    fields.push((key, "bool".into()));
                }
                _ => {
                    body.parse::<Token![:]>()?;
                    let field = body
                        .parse::<Type>()?
                        .into_token_stream()
                        .to_string()
                        .replace(' ', "")
                        .replace("<'a>", "");
                    if let Some(id) = id {
                        ids.push(format!("{id}: '{}'", key.trim_start_matches("r#")));
                    }
                    fields.push((key, field));
                    // The Rust implementations supply defaults and companion rules.
                    if body.parse::<Option<Token![=]>>()?.is_some() {
                        body.parse::<syn::Expr>()?;
                    }
                    while body.parse::<Option<Token![,]>>()?.is_some() && body.peek(Ident) {
                        body.parse::<Ident>()?;
                        if body.parse::<Option<Token![=]>>()?.is_some() {
                            body.parse::<LitInt>()?;
                        }
                    }
                    continue;
                }
            }
            body.parse::<Option<Token![,]>>()?;
        }
        if kind == "lcf_enum" {
            return Ok(());
        }
        let base = if kind == "lcf_struct" {
            self.register(&format!("UnindexedList<{name}>"), &format!("UnindexedList<{ty}>"));
            writeln!(self.records, "{name:?} => record::<{ty}>(args),").unwrap();
            fields.push(("unknown_chunks".into(), "UnknownChunks".into()));
            match name.as_str() {
                "Database" | "Map" | "Save" => "FileRecord",
                _ => "Record",
            }
        } else {
            "Model"
        };
        self.model(&name, &ty, base, &fields, &ids);
        Ok(())
    }
}

fn read_schema() -> Schema {
    let mut schema = Schema {
        python: "# Generated by python/build.rs. Set RM2K_GENERATE=1 and run cargo check -p rm2k-python to \
                 update.\nfrom __future__ import annotations\n\nfrom array import array\nfrom .. import _native\nfrom ..diag import Context, \
                 Engine\nfrom ..model import BitArray, Command, FileRecord, Model, OpenEnum, Record, TreeMapBase, \
                 UnknownChunk\n"
            .into(),
        ..Schema::default()
    };
    for file in [
        "raw",
        "rpg/treemap",
        "rpg/enums",
        "rpg/flags",
        "rpg/ldb",
        "rpg/lmu",
        "rpg/lmt",
        "rpg/lsd",
    ] {
        let path = format!("../src/{file}.rs");
        println!("cargo:rerun-if-changed={path}");
        for item in syn::parse_file(&fs::read_to_string(path).unwrap()).unwrap().items {
            match item {
                Item::Macro(item) => {
                    let kind = item.mac.path.segments.last().unwrap().ident.to_string();
                    match kind.as_str() {
                        "lcf_struct" | "lcf_flags" | "lcf_enum" => {
                            (|input: ParseStream<'_>| schema.declaration(&kind, input))
                                .parse2(item.mac.tokens)
                                .unwrap();
                        }
                        "lcf_strings" => {
                            let mut tokens = item.mac.tokens.into_iter();
                            let name = tokens.next().unwrap();
                            let TokenTree::Group(group) = tokens.last().unwrap() else {
                                unreachable!()
                            };
                            let keys = group
                                .stream()
                                .into_iter()
                                .filter_map(|t| {
                                    if let TokenTree::Ident(id) = t {
                                        Some(format!("'{id}',"))
                                    } else {
                                        None
                                    }
                                })
                                .collect::<Vec<_>>();
                            writeln!(schema.python, "{name}._strings = ({})", keys.join(" ")).unwrap();
                        }
                        _ => {}
                    }
                }
                Item::Struct(item) if matches!(item.vis, syn::Visibility::Public(_)) => {
                    if matches!(item.fields, syn::Fields::Unnamed(_)) {
                        continue;
                    }
                    let name = item.ident.to_string();
                    let ty = if item.generics.params.is_empty() {
                        name.clone()
                    } else {
                        format!("{name}<'_>")
                    };
                    let fields = item
                        .fields
                        .into_iter()
                        .map(|f| {
                            (
                                f.ident.unwrap().to_string(),
                                f.ty.into_token_stream()
                                    .to_string()
                                    .replace(' ', "")
                                    .replace("<'a>", ""),
                            )
                        })
                        .collect::<Vec<_>>();
                    let base = match name.as_str() {
                        "TreeMap" => "TreeMapBase",
                        "EventCommand" | "MoveCommand" => "Command",
                        _ => {
                            schema.register(&name, &ty);
                            "Model"
                        }
                    };
                    schema.model(&name, &ty, base, &fields, &[]);
                }
                _ => {}
            }
        }
    }
    schema
}

fn main() {
    let mut schema = read_schema();
    writeln!(
        schema.python,
        "\n__all__ = ({})",
        schema
            .names
            .iter()
            .map(|name| format!("'{name}',"))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .unwrap();
    for ty in [
        "i32",
        "bool",
        "i16",
        "u32",
        "f64",
        "u8",
        "i8",
        "DbStr",
        "BitArray",
        "DatabaseVersion",
        "Packed<u8>",
        "Packed<i16>",
        "Packed<i32>",
        "Packed<u32>",
        "StrList",
        "EventCommandList",
        "MoveCommandList",
    ] {
        let rust = match ty {
            "DbStr" | "BitArray" | "StrList" | "EventCommandList" | "MoveCommandList" => format!("{ty}<'_>"),
            _ => ty.to_string(),
        };
        schema.register(ty, &rust);
    }
    // The sdist hoists `bindings` next to pyproject.toml, one level above this package.
    let path = if PathBuf::from("../bindings").is_dir() {
        "../bindings/rm2k/rpg/__init__.py"
    } else {
        "bindings/rm2k/rpg/__init__.py"
    };
    println!("cargo:rerun-if-env-changed=RM2K_GENERATE");
    println!("cargo:rerun-if-changed={path}");
    if !fs::read_to_string(path).is_ok_and(|text| text.replace("\r\n", "\n") == schema.python) {
        assert!(
            env::var("RM2K_GENERATE").as_deref() == Ok("1"),
            "stale Python models, set RM2K_GENERATE=1 and run cargo check -p rm2k-python"
        );
        fs::write(path, &schema.python).unwrap();
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("models.rs"), schema.rust).unwrap();
    fs::write(
        out.join("dispatch.rs"),
        format!(
            "match name {{ {} {} _ => Err(PyValueError::new_err(name.to_owned())) }}",
            schema.records, schema.fields
        ),
    )
    .unwrap();
}
