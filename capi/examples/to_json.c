#include <rm2k/rm2k.h>

#include "yyjson/yyjson.h"

#include <stdio.h>
#include <stdlib.h>

// Built against a no_std rm2k-capi (see the build steps below), which has no allocator of its own:
// give it one via rm2k_set_allocator before any other allocating rm2k_* call. malloc/free happen to
// be available here; a freestanding target would back the hook with its own heap.
static uint8_t* host_alloc(size_t size, size_t align) {
    if (size == 0) {
        size = 1;
    }
    // malloc only guarantees alignof(max_align_t) (16 bytes on every target here); stricter
    // alignment goes through the platform's aligned allocator (MSVC's UCRT has no aligned_alloc).
    if (align <= 16) {
        return (uint8_t*)malloc(size);
    }
#ifdef _WIN32
    return (uint8_t*)_aligned_malloc(size, align);
#else
    size_t rounded = (size + align - 1) & ~(align - 1);
    return (uint8_t*)aligned_alloc(align, rounded);
#endif
}

static void host_free(uint8_t* ptr, size_t size, size_t align) {
    (void)size;
    if (align <= 16) {
        free(ptr);
        return;
    }
#ifdef _WIN32
    _aligned_free(ptr);
#else
    free(ptr);
#endif
}

static uint8_t* read_file(const char* path, size_t* out_len) {
    FILE* file = fopen(path, "rb");
    if (!file) {
        return NULL;
    }
    fseek(file, 0, SEEK_END);
    long size = ftell(file);
    fseek(file, 0, SEEK_SET);
    if (size < 0) {
        fclose(file);
        return NULL;
    }
    uint8_t* buf = malloc((size_t)size ? (size_t)size : 1);
    if (!buf) {
        fclose(file);
        return NULL;
    }
    size_t got = fread(buf, 1, (size_t)size, file);
    fclose(file);
    *out_len = got;
    return buf;
}

/* Latin-1 -> UTF-8, one code point per input byte. Caller frees with free(). */
static char* latin1_to_utf8(const uint8_t* data, size_t len, size_t* out_len) {
    char* buf = malloc((len * 2) + 1);
    size_t width = 0;
    for (size_t idx = 0; idx < len; idx++) {
        uint8_t byte = data[idx];
        if (byte < 0x80) {
            buf[width++] = (char)byte;
        } else {
            buf[width++] = (char)(0xC0 | (byte >> 6));
            buf[width++] = (char)(0x80 | (byte & 0x3F));
        }
    }
    buf[width] = '\0';
    *out_len = width;
    return buf;
}

/* Adds `key` to `obj` with the bytes as Latin-1-mapped UTF-8, copied into `doc`. */
static void add_bytes(yyjson_mut_doc* doc, yyjson_mut_val* obj, const char* key, Rm2kBytes bytes) {
    size_t utf8_len = 0;
    char* utf8 = latin1_to_utf8(bytes.data, bytes.len, &utf8_len);
    yyjson_mut_obj_add_strncpy(doc, obj, key, utf8, utf8_len);
    free(utf8);
}

static const char* const LIST_NAMES[] = {
    "actors",  "skills",     "items",    "enemies",  "troops",     "states",
    "classes", "animations", "chipsets", "terrains", "attributes", "commonEvents",
};
static const Rm2kDbList LIST_IDS[] = {
    RM2K_DB_LIST_ACTORS,   RM2K_DB_LIST_SKILLS,   RM2K_DB_LIST_ITEMS,      RM2K_DB_LIST_ENEMIES,
    RM2K_DB_LIST_TROOPS,   RM2K_DB_LIST_STATES,   RM2K_DB_LIST_CLASSES,    RM2K_DB_LIST_ANIMATIONS,
    RM2K_DB_LIST_CHIPSETS, RM2K_DB_LIST_TERRAINS, RM2K_DB_LIST_ATTRIBUTES, RM2K_DB_LIST_COMMON_EVENTS,
};
#define LIST_COUNT (sizeof(LIST_IDS) / sizeof(LIST_IDS[0]))

static yyjson_mut_doc* build_database_json(const Rm2kDatabase* database) {
    yyjson_mut_doc* doc = yyjson_mut_doc_new(NULL);
    yyjson_mut_val* root = yyjson_mut_obj(doc);
    yyjson_mut_doc_set_root(doc, root);

    yyjson_mut_obj_add_str(doc, root, "engine", rm2k_database_engine(database) == RM2K_ENGINE_R2K3 ? "2k3" : "2k");
    add_bytes(doc, root, "header", rm2k_database_header(database));

    yyjson_mut_val* lists = yyjson_mut_obj(doc);
    yyjson_mut_obj_add_val(doc, root, "lists", lists);

    for (size_t list_idx = 0; list_idx < LIST_COUNT; list_idx++) {
        yyjson_mut_val* arr = yyjson_mut_arr(doc);
        yyjson_mut_obj_add_val(doc, lists, LIST_NAMES[list_idx], arr);

        size_t count = rm2k_database_list_len(database, LIST_IDS[list_idx]);
        for (size_t idx = 0; idx < count; idx++) {
            Rm2kNamed entry;
            if (!rm2k_database_list_get(database, LIST_IDS[list_idx], idx, &entry)) {
                break;
            }

            yyjson_mut_val* item = yyjson_mut_arr_add_obj(doc, arr);
            yyjson_mut_obj_add_int(doc, item, "id", entry.id);
            add_bytes(doc, item, "name", entry.name);
        }
    }

    return doc;
}

int main(int argc, char** argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: to_json <RPG_RT.ldb> [out.json]\n");
        return 2;
    }

    rm2k_set_allocator(host_alloc, host_free);

    size_t len = 0;
    uint8_t* data = read_file(argv[1], &len);
    if (!data) {
        fprintf(stderr, "could not read %s\n", argv[1]);
        return 1;
    }

    Rm2kDiagnostics* diagnostics = rm2k_diagnostics_new();
    Rm2kError error = RM2K_ERROR_OK;
    Rm2kDatabase* database = rm2k_database_load(data, len, diagnostics, &error);
    free(data);

    if (!database) {
        fprintf(stderr, "load failed: error %d\n", (int)error);
        rm2k_diagnostics_free(diagnostics);
        return 1;
    }

    size_t diag_count = rm2k_diagnostics_count(diagnostics);
    if (diag_count > 0) {
        fprintf(stderr, "%zu diagnostic(s) while loading:\n", diag_count);
        for (size_t i = 0; i < diag_count; i++) {
            Rm2kDiagnostic diag;
            if (rm2k_diagnostics_get(diagnostics, i, &diag)) {
                fprintf(
                    stderr,
                    "  chunk 0x%x @ offset %u: %s\n",
                    diag.chunk_id,
                    diag.offset,
                    rm2k_diagnostic_kind_name(diag.kind)
                );
            }
        }
    }

    yyjson_mut_doc* doc = build_database_json(database);

    FILE* out = stdout;
    if (argc >= 3) {
        out = fopen(argv[2], "wb");
        if (!out) {
            fprintf(stderr, "could not open %s for writing\n", argv[2]);
            yyjson_mut_doc_free(doc);
            rm2k_database_free(database);
            rm2k_diagnostics_free(diagnostics);
            return 1;
        }
    }

    int status = 0;
    yyjson_write_err write_err;
    if (!yyjson_mut_write_fp(out, doc, YYJSON_WRITE_PRETTY, NULL, &write_err)) {
        fprintf(stderr, "JSON write failed: %s\n", write_err.msg);
        status = 1;
    }

    // Buffered bytes can still fail to reach their destination here.
    if ((out != stdout ? fclose(out) : fflush(out)) != 0) {
        fprintf(stderr, "JSON write failed on close\n");
        status = 1;
    }
    yyjson_mut_doc_free(doc);
    rm2k_database_free(database);
    rm2k_diagnostics_free(diagnostics);
    return status;
}
