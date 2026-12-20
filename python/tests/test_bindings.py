import gc
import io
import json
import threading
import unittest
from pathlib import Path

import rm2k as r
from rm2k import field, schema, wire
from rm2k.model import OpenEnum, Record

FIXTURES = Path(__file__).resolve().parents[2] / "tests" / "fixtures"
FILES = {
    r.Database: "RPG_RT.ldb", r.Map: "Map0001.lmu",
    r.TreeMap: "RPG_RT.lmt", r.Save: "Save01.lsd",
}


def fixture(cls):
    return (FIXTURES / FILES[cls]).read_bytes()


class BindingTests(unittest.TestCase):
    def test_golden(self):
        for cls in FILES:
            with self.subTest(cls=cls):
                data = fixture(cls)
                value = cls.load(data, strict=True)
                self.assertEqual(value.diagnostics, [])
                self.assertEqual(value.dumps(r.Engine.R2K), data)
                self.assertEqual(value.encoded_size(r.Engine.R2K), len(data))
                stream = io.BytesIO()
                self.assertEqual(value.dump(stream, r.Engine.R2K), len(data))
                self.assertEqual(stream.getvalue(), data)
                self.assertEqual(cls.from_dict(value.to_dict()), value)
                human = json.loads(json.dumps(value.to_dict(human_readable=True)))
                self.assertEqual(cls.from_dict(human, human_readable=True), value)
        tree = r.TreeMap.load(fixture(r.TreeMap))
        cur = r.Cursor(tree.write_inline() + b"tail")
        self.assertEqual(r.TreeMap.read_inline(cur), tree)
        self.assertEqual(cur.remaining, b"tail")

    def test_all_types(self):
        counts = [0, 0, 0]
        for name, cls in vars(r.rpg).items():
            if not isinstance(cls, type) or cls.__module__ != r.rpg.__name__:
                continue
            self.assertIs(getattr(r, name), cls)
            codec = field.Codec(cls)
            with self.subTest(name=name):
                if issubclass(cls, OpenEnum):
                    counts[0] += 1
                    for value in (*cls, cls(-333)):
                        self.assertEqual(codec.read(codec.write(value)), value)
                    continue
                for engine in r.Engine:
                    value = cls.defaults(engine)
                    sample = r.EventCommand(code=10) if cls is r.EventCommand else value
                    self.assertEqual(cls.from_dict(sample.to_dict()), sample)
                    if issubclass(cls, Record):
                        body = value.write_body(engine)
                        self.assertEqual(len(body), value.body_size(engine))
                        self.assertEqual(cls.read_stream(body, engine=engine), value)
                        self.assertEqual(codec.write(value, engine), body + b"\0")
                    elif name.endswith("Flags"):
                        self.assertEqual(codec.read(codec.write(value, engine)), value)
                counts[1] += issubclass(cls, Record)
                counts[2] += name.endswith("Flags")
        self.assertEqual(counts, [73, 62, 10])

    def test_edits_and_setup(self):
        db = r.Database.load(fixture(r.Database))
        self.assertEqual(db.engine, r.Engine.R2K)
        actor = r.Actor(id=2, name=b"\xff\\\0")
        db.actors.append(actor)
        del db.actors[0]
        db.setup(r.Engine.R2K3)
        self.assertEqual(actor.final_level, 99)
        self.assertEqual(len(actor.parameters.maxhp), 99)
        self.assertEqual(dict(actor.strings())["name"], actor.name)
        self.assertEqual(r.Database.load(db.dumps(r.Engine.R2K3)).actors[0].name, actor.name)
        actor.name = "invalid"
        with self.assertRaises(TypeError):
            db.dumps()
        actor.name = b"Alex"
        actor.id = 1 << 32
        with self.assertRaises(OverflowError):
            db.dumps()
        with self.assertRaises(AttributeError):
            actor.typo = 0

    def test_engine_defaults_to_the_database(self):
        db = r.Database(actors=[r.Actor(id=1)])
        db.system.ldb_id = 2003
        db.actors[0].class_id = 5
        self.assertEqual(r.Database.load(db.dumps()).actors[0].class_id, 5)
        db.actors[0].final_level = -1
        db.setup()
        self.assertEqual(db.actors[0].final_level, 99)
        with self.assertRaises(TypeError):
            r.Map.defaults().dumps()

    def test_apply_chunk_keeps_other_fields(self):
        db = r.Database(actors=[r.Actor(id=1)])
        actor = db.actors[0]
        self.assertEqual(db.apply_chunk(0x17, b"\x00"), 0x17)
        self.assertIs(db.actors[0], actor)

    def test_custom_record_offsets(self):
        class Inner(schema.Record):
            flags = schema.Field(1, schema.Flags("a", "b"))
            number = schema.Field(2, schema.i32)

        class Outer(schema.Record):
            inner = schema.Field(1, Inner)

        ctx = r.Context()
        Outer.read_stream(b"\x01\x07\x01\x01\xff\x02\x01\x80\x00", ctx=ctx)
        self.assertEqual([d.offset for d in ctx.diagnostics], [4, 7])
        self.assertEqual(ctx.base, 0)

    def test_custom_record_matches_the_rust_codec(self):
        class Mirror(schema.Record, indexed=True):
            level = schema.Field(1, schema.i32, default=1)
            skill_id = schema.Field(2, schema.i32, default=1)

        for values in ({}, {"level": 5}, {"skill_id": 9}, {"level": 1, "skill_id": 2}, {"level": -3}):
            self.assertEqual(Mirror(**values).write_body(), r.Learning(**values).write_body(), values)
        body = r.Learning(level=4).write_body() + field.chunk(0x7F, b"x") + r.Learning(skill_id=3).write_body()
        mine, theirs = Mirror.read_stream(body), r.Learning.read_stream(body)
        self.assertEqual(mine.unknown_chunks, theirs.unknown_chunks)
        self.assertEqual((mine.level, mine.skill_id), (theirs.level, theirs.skill_id))

    def test_opaque_data(self):
        bits = r.BitArray(b"\x00\x07\xff")
        self.assertEqual(list(bits), [False, True, True])
        self.assertEqual(field.bit_array.write(bits), bytes(bits))
        value = r.Actor(name=b"\x80\\\n")
        self.assertEqual(value.to_dict(human_readable=True)["name"], r"\x80\\\x0a")
        value.unknown_chunks = [r.UnknownChunk(240, b"x", 1)] * 68
        loaded = r.Actor.read_stream(value.write_body())
        self.assertEqual(loaded.unknown_chunks, value.unknown_chunks)
        self.assertEqual(loaded.write_body(), value.write_body())
        loaded.unknown_chunks[0].id = 0
        with self.assertRaises(ValueError):
            loaded.write_body()
        self.assertTrue(field.f64.differs(-0., 0.))

    def test_diagnostics(self):
        data = fixture(r.Map).replace(wire.LMU_HEADER, b"x" * len(wire.LMU_HEADER))
        reports = []
        obj = r.Map.load(data, callback=reports.append)
        self.assertEqual(obj.diagnostics, reports)
        self.assertIs(reports[0].kind, r.DiagKind.BadMagic)
        self.assertEqual(obj.dumps(r.Engine.R2K, preserve_header=True), data)
        self.assertEqual(obj.dumps(r.Engine.R2K), fixture(r.Map))
        with self.assertRaises(r.StrictError) as caught:
            r.Map.load(data, strict=True)
        self.assertEqual(caught.exception.diagnostic, reports[0])
        with self.assertRaises(r.UnexpectedEof):
            r.Map.load(b"\x10")
        ctx = r.Context(limit=0)
        self.assertEqual(list(r.ChunkIter(b"\x01\x08x", ctx=ctx))[0].data, b"x")
        self.assertGreater(ctx.dropped, 0)
        with self.assertRaises(ZeroDivisionError):
            r.Map.load(data, callback=lambda d: 1 / 0)

    def test_sinks(self):
        class Short(io.BytesIO):
            def write(self, data):
                return super().write(data[:7])

        class Broken:
            def write(self, data):
                raise OSError("simulated failure")

        obj = r.Map.load(fixture(r.Map))
        stream = Short()
        obj.dump(stream, r.Engine.R2K)
        self.assertEqual(stream.getvalue(), fixture(r.Map))
        with self.assertRaisesRegex(OSError, "simulated"):
            obj.dump(Broken(), r.Engine.R2K)
        with self.assertRaises(r.BufferFull):
            obj.dump(r.SliceSink(bytearray(1)), r.Engine.R2K)
        sink = r.CountSink()
        obj.dump(sink, r.Engine.R2K)
        self.assertEqual(len(sink), obj.encoded_size(r.Engine.R2K))

    def test_wire_and_cursor_recovery(self):
        ctx = r.Context()
        cur = r.Cursor(b"\x81\x80\x80\x80\x80\x01\x80", 100, ctx=ctx)
        self.assertTrue(cur.varint_checked("Test", 2).overflow)
        self.assertEqual(cur.varint_lenient("Test", 2), 0)
        self.assertEqual([(d.offset, d.chunk_id, d.kind) for d in ctx.diagnostics],
                         [(100, 2, r.DiagKind.BadVarint), (106, 2, r.DiagKind.ShortChunk)])
        cur = r.Cursor(b"\x01\x01x\x01\x01y\0tail", 10)
        chunks = cur.chunks()
        self.assertEqual(chunks.find(1).data, b"y")
        self.assertTrue(chunks.terminated)
        self.assertEqual(chunks.tail, b"tail")
        self.assertEqual(cur.offset, 17)
        self.assertEqual(cur.take(5), None)
        self.assertEqual(cur.take_rest(), b"tail")
        self.assertEqual(r.Cursor(b"\xff\xff").i16_le(), -1)
        self.assertEqual(r.Cursor(bytes(8)).f64_le(), 0.0)

    def test_stream_and_raw_types(self):
        db = r.Database()
        db.unknown_chunks.append(r.UnknownChunk(240, b"x" * 70000))
        stream = io.BytesIO()
        db.dump(stream)
        self.assertEqual(stream.getvalue(), db.dumps())
        self.assertEqual(r.Database.load(db.dumps()).unknown_chunks, db.unknown_chunks)
        for codec, values in [
            (field.str_list, [b"", b"x", b"", b"", b"\x80"]),
            (field.packed(field.i16), [-32768, 32767]),
            (field.packed(field.u32), [0xffffffff]),
            (field.unindexed(r.Actor), [r.Actor(name=b"a")]),
        ]:
            data = codec.write(values)
            self.assertEqual(codec.size(values), len(data))
            self.assertEqual(list(codec.read(data)), values)
        with self.assertRaises(ValueError):
            r.Actor.from_dict(dict(r.Actor().to_dict(), name=r"\q"), human_readable=True)

    def test_low_level(self):
        for value in (0, 127, 128, 300, 0xffffffff):
            self.assertEqual(wire.decode_varint(wire.encode_varint(value)), (value, wire.varint_len(value), False))
        self.assertEqual(wire.decode_varint64(wire.encode_varint64(2**64 - 1)).value, 2**64 - 1)
        self.assertIsNone(wire.decode_varint(b"\x80"))
        cur = r.Cursor(fixture(r.Map))
        self.assertEqual(cur.read_magic(), wire.LMU_HEADER)
        data = cur.remaining
        groups = r.CommandLists.in_map(data, cur.offset)
        cmd = next(next(groups).commands())
        events = cur.chunks().find(r.event.path.MAP_EVENTS)
        event = next(r.ListWalker(events.data, events.offset))
        self.assertEqual(event.id, 1)
        del groups, cur, data
        gc.collect()
        self.assertEqual(cmd.string, b"Open")
        self.assertEqual(list(cmd.params()), [1, 2])
        self.assertEqual(cmd.param(1), 2)
        self.assertEqual(cmd.code, 10110)
        move = r.MoveCommand(code=32, parameter_a=3)
        self.assertEqual(next(r.MoveCommandIter(field.move_commands.write([move]))).parameter_a, 3)
        codec = field.indexed(r.Actor)
        values = [r.Actor(id=3, name=b"x")]
        cursor = r.Cursor(codec.write(values) + b"tail")
        self.assertEqual(codec.read_inline(cursor), values)
        self.assertEqual(cursor.remaining, b"tail")
        obj = r.Actor()
        self.assertEqual(obj.apply_chunk(1, b"name"), 1)
        self.assertEqual(obj.name, b"name")
        self.assertIsNone(obj.apply_chunk(240, b"ignored"))

    def test_custom_codecs(self):
        class Direction(schema.OpenEnum):
            LEFT = 1
            RIGHT = 2

        class Options(schema.Record):
            flags = schema.Field(1, schema.Flags("x", "y", only_2k3=("y",)))
            direction = schema.Field(2, schema.EnumCodec(Direction))
            name = schema.Field(4, schema.db_str, size=3)
            actor = schema.Field(5, schema.Codec(r.Actor))

        value = Options(direction=Direction(89), name=b"hello")
        value.flags["y"] = True
        value.actor.name = b"NPC"
        data = value.write_body(r.Engine.R2K3)
        self.assertEqual(Options.read_stream(data, engine=r.Engine.R2K3), value)
        self.assertFalse(Options.read_stream(value.write_body()).flags["y"])
        self.assertEqual(dict(value.strings()), {"name": b"hello"})
        self.assertEqual(r.ChunkIter(data).find(3).data, b"\x05")

    def test_custom_schema(self):
        class Position(schema.Record, indexed=True):
            x = schema.Field(1, schema.i32)
            y = schema.Field(2, schema.i32, is2k3=True)

        class Positions(schema.Record):
            items = schema.Field(2, schema.ListCodec(Position), count=1)

        value = Position(id=7, x=300, y=2)
        self.assertEqual(value.write_body(), b"\x01\x02\x82\x2c")
        value.unknown_chunks.append(r.UnknownChunk(8, b"test", 1))
        obj = Positions(items=[value])
        data = obj.write_body(r.Engine.R2K3)
        self.assertEqual(data[:3], b"\x01\x01\x01")
        self.assertEqual(Positions.read_stream(data, engine=r.Engine.R2K3), obj)
        with self.assertRaises(r.StrictError):
            Position.read_stream(b"\x01\x01\x01" * 2, ctx=r.Context(strict=True))

    def test_audit_regressions(self):
        # 1. schema.Record.read() reports ShortChunk even if last payload byte is 0x00 or cur.pos == 0
        class Single(schema.Record):
            x = schema.Field(1, schema.i32)

        for payload in (b"\x01\x01\x00", b"\x80"):
            ctx = r.Context()
            Single.read(payload, ctx=ctx, owner="Outer", id=1)
            self.assertIn(r.DiagKind.ShortChunk, [d.kind for d in ctx.diagnostics])

        # 2. Context(strict=True) stays latched across drain(), report(), and _Reader.__next__()
        ctx = r.Context(strict=True)
        with self.assertRaises(r.StrictError) as first:
            ctx.report("Test", 1, 0, r.DiagKind.BadVarint)
        with self.assertRaises(r.StrictError) as second:
            ctx.report("Test", 2, 4, r.DiagKind.ShortChunk)
        self.assertEqual(first.exception.diagnostic, second.exception.diagnostic)
        self.assertEqual(len(ctx.diagnostics), 1)

        # 3. schema.Flags.write() preserves bit positions when only_2k3 is non-trailing
        flags = schema.Flags("a", "b", "c", only_2k3=("b",))
        raw = flags.write({"a": False, "b": False, "c": True}, r.Engine.R2K)
        self.assertEqual(flags.read(raw, ctx=r.Context(), owner="T", id=1), {"a": False, "b": False, "c": True})

        # 4. event_command_len and encode_varint raise OverflowError above u32::MAX
        with self.assertRaises(OverflowError):
            r.event.event_command_len(0, 0, 1 << 32, [])
        with self.assertRaises(OverflowError):
            r.event.event_command_len(0, 0, 0xFFFF_FFFF, [])
        with self.assertRaises(OverflowError):
            r.wire.encode_varint(1 << 32)

        # 5. serde.restore validation edge cases
        from rm2k.serde import restore
        bits = restore(r.BitArray, (b for b in [True, False, True]), False)
        self.assertEqual(list(bits), [True, False, True])
        with self.assertRaises(ValueError):
            restore(r.UnknownChunk, {"id": True, "data": [], "anchor": 0}, False)
        with self.assertRaises(ValueError):
            restore(r.UnknownChunk, {"id": 1, "data": [], "anchor": -1}, False)
        with self.assertRaises(TypeError):
            restore(r.rpg.SkillHpType, True, False)
        with self.assertRaises(TypeError):
            restore(bytes, 123, True)

        # 6. EventCommandRef.params() handles truncated raw_params without AttributeError
        cmd = r.event.EventCommandRef(10110, 0, memoryview(b""), memoryview(b""), 2)
        self.assertEqual(list(cmd.params()), [])

        # 7. TreeMap.read_inline respects cursor.pos > 0 after read_magic()
        tree = r.rpg.TreeMap.defaults()
        tree.active_node = 42
        raw_lmt = b"\x0aLcfMapTree" + tree.write_inline()
        cur = r.Cursor(raw_lmt)
        self.assertEqual(cur.read_magic(), b"LcfMapTree")
        parsed_tree = r.rpg.TreeMap.read_inline(cur)
        self.assertEqual(parsed_tree.active_node, 42)
        self.assertEqual(cur.pos, len(raw_lmt))

        # 8. A skipped 2003-only flag keeps its bit position, as in the Rust writer
        flags = r.schema.Flags("a", "b", "c", only_2k3=("b",))
        every = {"a": True, "b": True, "c": True}
        self.assertEqual(flags.write(every, r.Engine.R2K), b"\x05")
        self.assertEqual(flags.write(every, r.Engine.R2K3), b"\x07")

        # 9. schema.Record.write_body accepts plain list unknown_chunks and nested size+persist_companion
        s = Single(x=5)
        s.unknown_chunks = [r.UnknownChunk(9, b"z", 1)]
        self.assertEqual(s.write_body(), b"\x01\x01\x05\x09\x01z")

        class Outer(schema.Record):
            inner = schema.Field(2, Single, size=1, persist_companion=True)

        self.assertEqual(Outer(inner=Single(x=5)).write_body(), b"\x01\x01\x04\x02\x04\x01\x01\x05\x00")

        # 10. _native.codec accepts 7 args with default start=0
        self.assertIsInstance(
            r._native.codec("TreeMap", "defaults", None, None, b"", r.Context()._native, 0),
            r.rpg.TreeMap,
        )

        # 11. Cursor.consume() does not emit a duplicate ShortChunk on truncated chunk headers
        ctx = r.Context()
        r.Cursor(b"\x80", ctx=ctx).consume("Test")
        self.assertEqual([d.kind for d in ctx.diagnostics], [r.DiagKind.ShortChunk])

        # 12. Context.report() sets latched before invoking callback in strict mode
        seen_abort = []
        ctx = r.Context(strict=True, callback=lambda _d: seen_abort.append(ctx.should_abort))
        with self.assertRaises(r.StrictError):
            ctx.report("Test", 1, 0, r.DiagKind.BadVarint)
        self.assertEqual(seen_abort, [True])

    def test_post_audit_fixes_and_coverage(self):
        # 1. Core ChunkIter::next consumes truncated varint header without duplicate TrailingBytes.
        db_trunc = r.Database.load(b"\x0bLcfDataBase\x80")
        self.assertEqual([d.kind for d in db_trunc.diagnostics], [r.DiagKind.ShortChunk])

        # 2. schema.Record._read_stream uses explicit ctx when given a Cursor.
        class Single(schema.Record):
            x = schema.Field(1, schema.i32)

        cur_ctx = r.Context()
        explicit_ctx = r.Context(strict=True)
        with self.assertRaises(r.StrictError):
            Single.read_stream(r.Cursor(b"\x80", ctx=cur_ctx), ctx=explicit_ctx)
        self.assertEqual(cur_ctx.diagnostics, [])

        # 3. ChunkIter.broken catches BadVarint and Record.read does not double-report ShortChunk.
        c_ctx = r.Context()
        r.Cursor(b"\x81\x80\x80\x80\x80\x01", ctx=c_ctx).consume("T")
        self.assertEqual([d.kind for d in c_ctx.diagnostics], [r.DiagKind.BadVarint])

        for payload, expected in [(b"\x80", r.DiagKind.ShortChunk), (b"\x01\x02\x01", r.DiagKind.ChunkOverrun)]:
            rec_ctx = r.Context()
            Single.read(payload, ctx=rec_ctx, owner="Outer", id=1)
            self.assertEqual([d.kind for d in rec_ctx.diagnostics], [expected])

        # 4. ListCodec.read checks element termination, guards budget tail, and uses count offset.
        list_codec = schema.ListCodec(Single)
        l_ctx = r.Context()
        list_codec.read(b"\x01\x01\x01\x01", ctx=l_ctx, owner="Outer", id=9)
        self.assertEqual([d.kind for d in l_ctx.diagnostics], [r.DiagKind.ShortChunk])
        neg_ctx = r.Context()
        cur_off = r.Cursor(b"\x8f\xff\xff\xff\x7f", base=50, ctx=neg_ctx)
        self.assertEqual(cur_off.varint_lenient("Outer", 9), -1)
        neg_ctx2 = r.Context()
        list_codec.read(wire.encode_varint(0xFFFFFFFF), ctx=neg_ctx2, owner="Outer", id=9)
        self.assertEqual([(d.offset, d.kind) for d in neg_ctx2.diagnostics], [(0, r.DiagKind.BadVarint)])

        # 5. serde.restore enforces Parameters, EventCommand, and MoveCommand invariants.
        bad_params = r.Parameters()
        bad_params.maxhp = type(bad_params.maxhp)("h", [1])
        with self.assertRaises(ValueError):
            r.Actor.from_dict(r.Actor(parameters=bad_params).to_dict())
        with self.assertRaises(ValueError):
            r.EventCommand.from_dict(r.EventCommand(code=0).to_dict())
        with self.assertRaises(ValueError):
            r.MoveCommand.from_dict(r.MoveCommand(code=1, string=b"oops").to_dict())
        with self.assertRaises(ValueError):
            r.MoveCommand.from_dict(r.MoveCommand(code=32, parameter_b=9).to_dict())

        # 6. Subclassing Model works, unrelated same-named class is rejected, Context.base restores.
        class SubActor(r.Actor):
            pass

        sub = SubActor(name=b"Sub")
        self.assertEqual(r.Actor.read_stream(sub.write_body()).name, b"Sub")
        saved_sub = r.Database(actors=[sub]).dumps()
        self.assertEqual(r.Database.load(saved_sub).actors[0].name, b"Sub")

        class Actor:
            pass

        with self.assertRaises(TypeError):
            r.Database(actors=[Actor()]).dumps()  # type: ignore[list-item]

        base_ctx = r.Context()
        r.Actor.read_stream(b"\x01\x01a\x00", ctx=base_ctx)
        self.assertEqual(base_ctx.base, 0)

        # 7. rm2k.rpg.__all__ does not leak internal symbols into rm2k.*.
        for leaked in ("OpenEnum", "Model", "Record", "FileRecord", "TreeMapBase", "Command", "annotations"):
            self.assertFalse(hasattr(r, leaked), f"unexpected export {leaked}")

        # 8. Uncovered CommandLists, MoveCommandIter, Cursor, SliceSink, BitArray, wire, and field.Codec paths.
        ce = r.CommonEvent(id=4, event_commands=[r.EventCommand(code=10110, string=b"ce", parameters=[9])])
        db_body = r.Database(commonevents=[ce]).write_body()
        ce_lists = list(r.CommandLists.in_common_events(db_body))
        self.assertEqual(len(ce_lists), 1)
        self.assertEqual(ce_lists[0].page_id, 0)
        self.assertEqual(next(ce_lists[0].commands()).string, b"ce")

        tp = r.TroopPage(id=2, event_commands=[r.EventCommand(code=10110, string=b"be")])
        tr = r.Troop(id=5, pages=[tp])
        tr_body = r.Database(troops=[tr]).write_body()
        be_lists = list(r.CommandLists.in_battle_events(tr_body))
        self.assertEqual((be_lists[0].owner_id, be_lists[0].page_id), (5, 2))
        ev_it = be_lists[0].commands()
        self.assertEqual(next(ev_it).string, b"be")
        self.assertIsNone(next(ev_it, None))
        self.assertEqual(ev_it.tail, b"")

        moves = [
            r.MoveCommand(code=34, string=b"hero", parameter_a=2),
            r.MoveCommand(code=35, string=b"sfx", parameter_a=80, parameter_b=100, parameter_c=50),
        ]
        m_items = list(r.MoveCommandIter(field.move_commands.write(moves)))
        self.assertEqual((m_items[0].string, m_items[0].parameter_a), (b"hero", 2))
        self.assertEqual((m_items[1].string, m_items[1].parameter_c), (b"sfx", 50))
        m_ctx = r.Context()
        trunc_m = list(r.MoveCommandIter(b"\x22", ctx=m_ctx))
        self.assertEqual(len(trunc_m), 1)
        self.assertEqual(m_ctx.diagnostics[0].kind, r.DiagKind.ShortChunk)

        cur = r.Cursor(b"\x05\x04\x00\x00\x00\xfe\xff\xff\xff\x81\x00\x02hi")
        self.assertEqual(cur.peek(), 5)
        self.assertEqual(cur.u8(), 5)
        self.assertEqual(cur.u32_le(), 4)
        self.assertEqual(cur.i32_le(), -2)
        self.assertEqual(cur.varint64().value, 128)
        self.assertEqual(cur.lstring(), b"hi")
        cur.skip(0)
        with self.assertRaises(ValueError):
            cur.take(-1)
        with self.assertRaises(ValueError):
            cur.skip(-1)
        with self.assertRaises(r.UnexpectedEof):
            r.Cursor(b"\x05abc").read_magic()
        self.assertIsNone(r.Cursor(b"\x05abc").lstring_checked())

        lw = r.ListWalker(field.indexed(r.Learning).write([r.Learning(id=7, level=3, skill_id=9)]), 0)
        self.assertEqual(lw.remaining, 1)
        li = next(lw)
        self.assertEqual(li.find(2).cursor().varint().value, 9)
        self.assertEqual(len(list(li.chunks())), 2)

        buf = bytearray(8)
        ss = r.SliceSink(buf)
        self.assertEqual(ss.write(b"abc"), 3)
        self.assertEqual(bytes(ss.data), b"abc")
        self.assertEqual(len(ss), 3)
        with self.assertRaises(TypeError):
            r.SliceSink(b"readonly")

        class BadWriter:
            def write(self, data):
                return 0

        with self.assertRaises(r.WriteError):
            r.Map.defaults().dump(BadWriter(), r.Engine.R2K)

        bits = r.BitArray(b"\x01\x00\x01")
        self.assertEqual(len(bits[1:]), 2)
        bits[1] = 1
        self.assertTrue(bits[1])

        stream = io.BytesIO()
        wire.write_varint(stream, 300)
        wire.write_varint64(stream, 1 << 35)
        self.assertEqual(len(stream.getvalue()), wire.varint_len(300) + wire.varint64_len(1 << 35))

        for codec, val, other in [
            (field.i8, -5, 0),
            (field.u8, 250, 0),
            (field.i32, -12, 0),
            (field.boolean, True, False),
            (field.db_str, b"hi", b""),
            (field.database_version, 2, 0),
            (field.event_commands, [r.EventCommand(code=10, indent=0, string=b"", parameters=[])], []),
            (field.packed(field.u8), [1, 2, 3], []),
            (field.packed(field.i32), [-1, 2], []),
        ]:
            enc = codec.write(val)
            self.assertEqual(codec.size(val), len(enc))
            self.assertTrue(codec.differs(val, other))
            self.assertEqual(list(codec.read(enc)) if isinstance(val, list) else codec.read(enc), val)
        self.assertEqual(field.i32.defaults(), 0)
        self.assertEqual(field.db_str.element_count(b"abc"), 3)

    def test_unwritable_values_and_shared_budget(self):
        actor = r.Actor()
        actor.parameters.maxhp = actor.parameters.maxhp.__class__("h", [1, 2])
        route = r.MoveRoute(move_commands=[r.MoveCommand(code=1, parameter_a=5)])
        for value in [
            r.Database(actors=[actor]),
            r.Map(events=[r.Event(id=1, pages=[r.EventPage(id=1, event_commands=[r.EventCommand(code=0)])])]),
            r.Map(events=[r.Event(id=1, pages=[r.EventPage(id=1, move_route=route)])]),
        ]:
            with self.assertRaises(ValueError):
                value.dumps(r.Engine.R2K)
        # Setup still pads curves that are not the same length yet.
        actor.setup(r.Engine.R2K)
        self.assertEqual(len(actor.parameters.maxsp), 50)

        class Item(schema.Record):
            flag = schema.Field(1, field.boolean)

        ctx = r.Context()
        ctx._elements = (1 << 21) - 1
        codec = schema.ListCodec(Item)
        self.assertEqual(len(codec.read(b"\x01\x00", ctx=ctx, owner="Outer", id=1)), 1)
        self.assertEqual(codec.read(b"\x01\x00", ctx=ctx, owner="Outer", id=1), [])
        self.assertEqual([d.kind for d in ctx.diagnostics], [r.DiagKind.EntryBudgetExhausted])

    def test_shared_codec_works_on_another_thread(self):
        r.Actor.defaults()
        errors = []

        def work():
            try:
                self.assertEqual(r.Actor.defaults(), r.Actor.defaults())
            except BaseException as error:  # the native error is not an Exception subclass
                errors.append(error)

        thread = threading.Thread(target=work)
        thread.start()
        thread.join()
        self.assertEqual(errors, [])
