#include <rm2k/rm2k.h>

#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures = 0;
static int checks = 0;

/* malloc covers the alignments used by this test. */
static uint8_t* test_alloc(size_t size, size_t align) {
    if (align > _Alignof(max_align_t)) {
        return NULL;
    }
    return malloc(size ? size : 1);
}

static void test_free(uint8_t* ptr, size_t size, size_t align) {
    (void)size;
    (void)align;
    free(ptr);
}

#define CHECK(cond) \
    do { \
        checks++; \
        if (!(cond)) { \
            printf("FAIL %s:%d  %s\n", __FILE__, __LINE__, #cond); \
            failures++; \
        } \
    } while (0)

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

/* --------------------------------------------------------------------------------------------
 * Tests that need no game files
 * --------------------------------------------------------------------------------------------
 */

static void test_null_arguments_are_rejected(void) {
    Rm2kError err = RM2K_ERROR_OK;
    CHECK(rm2k_database_load(NULL, 0, NULL, &err) == NULL);
    CHECK(err == RM2K_ERROR_NULL_ARGUMENT);

    /* Every free must tolerate NULL. */
    rm2k_database_free(NULL);
    rm2k_map_free(NULL);
    rm2k_tree_map_free(NULL);
    rm2k_save_free(NULL);
    rm2k_diagnostics_free(NULL);
    rm2k_buffer_free(NULL, 0);

    CHECK(rm2k_diagnostics_count(NULL) == 0);
    CHECK(!rm2k_diagnostics_get(NULL, 0, NULL));

    /* An empty body (`NULL` with `len == 0`, as `Rm2kBytes` spells an empty run) is valid and empty;
     * `NULL` with a non-zero length is still rejected. */
    Rm2kChunkIter iter;
    Rm2kChunk chunk;
    CHECK(rm2k_chunk_iter_init(&iter, NULL, 0, 0));
    CHECK(!rm2k_chunk_iter_next(&iter, NULL, &chunk));
    CHECK(!rm2k_chunk_iter_init(&iter, NULL, 1, 0));

    static const uint8_t header_only[] = { 10, 'L', 'c', 'f', 'M', 'a', 'p', 'U', 'n', 'i', 't' };
    Rm2kBytes header, body;
    CHECK(rm2k_split_header(header_only, sizeof header_only, &header, &body));
    CHECK(body.len == 0 && body.data == NULL);
    CHECK(rm2k_chunk_iter_init(&iter, body.data, body.len, 0));
}

static void test_truncated_input_is_an_error_not_a_crash(void) {
    const uint8_t empty[1] = { 0 };
    Rm2kError err = RM2K_ERROR_OK;
    CHECK(rm2k_database_load(empty, 0, NULL, &err) == NULL);
    CHECK(err == RM2K_ERROR_UNEXPECTED_EOF);
}

static void test_diagnostic_names(void) {
    CHECK(strcmp(rm2k_diagnostic_kind_name(RM2K_DIAG_UNKNOWN_CHUNK), "unknown chunk") == 0);
    CHECK(strcmp(rm2k_diagnostic_kind_name(RM2K_DIAG_BAD_MAGIC), "unexpected file magic") == 0);
    /* Out of range must clamp rather than read past the table. */
    CHECK(rm2k_diagnostic_kind_name(200) != NULL);
}

static void test_chunk_ids_are_exported(void) {
    CHECK(RM2K_CHUNK_MAP_EVENTS == 0x51);
    CHECK(RM2K_CHUNK_EVENT_PAGES == 0x05);
    CHECK(RM2K_CHUNK_EVENT_PAGE_COMMANDS == 0x34);
    CHECK(RM2K_CHUNK_DATABASE_TROOPS == 0x0F);
}

static void test_engine_follows_the_ldb_id(void) {
    CHECK(rm2k_engine_from_ldb_id(2003) == RM2K_ENGINE_R2K3);
    CHECK(rm2k_engine_from_ldb_id(2000) == RM2K_ENGINE_R2K);
}

static void test_split_header_and_chunks(void) {
    /* A length-prefixed "LcfMapUnit", then one chunk (id 11, payload "z") and the terminator. */
    static const uint8_t bytes[] = { 10, 'L', 'c', 'f', 'M', 'a', 'p', 'U', 'n', 'i', 't', 0x0B, 0x01, 'z', 0x00 };
    Rm2kBytes header, body;
    bool split = rm2k_split_header(bytes, sizeof bytes, &header, &body);
    CHECK(split);
    if (!split) {
        return;
    }
    CHECK(header.len == 10);
    if (header.len == 10 && header.data) {
        CHECK(memcmp(header.data, "LcfMapUnit", 10) == 0);
    }
    CHECK(body.len == 4);

    Rm2kChunk chunk;
    bool found = rm2k_chunk_find(body.data, body.len, 0, 0x0B, NULL, &chunk);
    CHECK(found);
    if (found) {
        /* The payload follows the id and length bytes, so it sits at file offset 2. */
        CHECK(chunk.offset == 2);
        CHECK(chunk.data.len == 1 && chunk.data.data && chunk.data.data[0] == 'z');
    }
    CHECK(!rm2k_chunk_find(body.data, body.len, 0, 0x0C, NULL, &chunk));

    Rm2kChunkIter iter;
    CHECK(rm2k_chunk_iter_init(&iter, body.data, body.len, 0));
    CHECK(rm2k_chunk_iter_next(&iter, NULL, &chunk));
    CHECK(chunk.id == 0x0B);
    CHECK(!rm2k_chunk_iter_next(&iter, NULL, &chunk));
}

static void test_overrun_chunk_is_cut_short_and_reported(void) {
    /* The chunk claims 9 bytes, but only 1 follows. */
    static const uint8_t body[] = { 0x0B, 0x09, 'a' };
    Rm2kDiagnostics* diag = rm2k_diagnostics_new();

    Rm2kChunkIter iter;
    Rm2kChunk chunk;
    CHECK(rm2k_chunk_iter_init(&iter, body, sizeof body, 0));
    CHECK(rm2k_chunk_iter_next(&iter, diag, &chunk));
    CHECK(chunk.data.len == 1);
    CHECK(!rm2k_chunk_iter_next(&iter, diag, &chunk));

    CHECK(rm2k_diagnostics_count(diag) == 1);
    Rm2kDiagnostic reported;
    CHECK(rm2k_diagnostics_get(diag, 0, &reported));
    CHECK(reported.kind == RM2K_DIAG_CHUNK_OVERRUN);
    rm2k_diagnostics_free(diag);
}

static void test_list_walker_yields_each_element(void) {
    /* Count 1, then element id 5 holding chunk 11 with payload "z". */
    static const uint8_t body[] = { 0x01, 0x05, 0x0B, 0x01, 'z', 0x00 };
    Rm2kListWalker walker;
    CHECK(rm2k_list_walker_init(&walker, body, sizeof body, 0, NULL));

    Rm2kListItem item;
    CHECK(rm2k_list_walker_next(&walker, NULL, &item));
    CHECK(item.id == 5);
    CHECK(!rm2k_list_walker_next(&walker, NULL, &item));
}

/* --------------------------------------------------------------------------------------------
 * Tests against a real game
 * --------------------------------------------------------------------------------------------
 */

static void test_database_round_trip(const char* path) {
    size_t len = 0;
    uint8_t* bytes = read_file(path, &len);
    if (!bytes) {
        printf("skip: cannot read %s\n", path);
        return;
    }

    Rm2kDiagnostics* diag = rm2k_diagnostics_new();
    Rm2kError err = RM2K_ERROR_OK;
    Rm2kDatabase* database = rm2k_database_load(bytes, len, diag, &err);
    CHECK(database != NULL);
    CHECK(err == RM2K_ERROR_OK);
    if (!database) {
        free(bytes);
        rm2k_diagnostics_free(diag);
        return;
    }

    printf("  %zu diagnostics\n", rm2k_diagnostics_count(diag));

    Rm2kBytes header = rm2k_database_header(database);
    CHECK(header.len == 11);
    if (header.len == 11 && header.data) {
        CHECK(memcmp(header.data, "LcfDataBase", 11) == 0);
    }

    /* Actor names come back as raw bytes. */
    size_t actors = rm2k_database_list_len(database, RM2K_DB_LIST_ACTORS);
    printf("  %zu actors, engine %s\n", actors, rm2k_database_engine(database) == RM2K_ENGINE_R2K3 ? "2003" : "2000");
    CHECK(actors > 0);

    Rm2kNamed first;
    bool got_first = rm2k_database_list_get(database, RM2K_DB_LIST_ACTORS, 0, &first);
    CHECK(got_first);
    if (got_first) {
        printf(
            "  actor[0] id=%d name=\"%.*s\"\n",
            first.id,
            (int)first.name.len,
            first.name.data ? (const char*)first.name.data : ""
        );
    }
    CHECK(!rm2k_database_list_get(database, RM2K_DB_LIST_ACTORS, actors, &first));

    /* Round-trip must be byte-exact. */
    size_t out_len = 0;
    uint8_t* out = rm2k_database_save(database, rm2k_database_engine(database), true, &out_len);
    CHECK(out != NULL);
    CHECK(out_len == len);
    CHECK(out && memcmp(out, bytes, len < out_len ? len : out_len) == 0);
    printf(
        "  round-trip %s (%zu bytes in, %zu out)\n",
        (out && out_len == len && memcmp(out, bytes, len) == 0) ? "EXACT" : "DIFFERS",
        len,
        out_len
    );
    rm2k_buffer_free(out, out_len);

    rm2k_database_free(database);
    rm2k_diagnostics_free(diag);
    free(bytes);
}

static void test_zero_copy_walk(const char* path) {
    size_t len = 0;
    uint8_t* bytes = read_file(path, &len);
    if (!bytes) {
        printf("skip: cannot read %s\n", path);
        return;
    }

    /* No handle, no allocation: the walkers work straight on our own buffer. */
    Rm2kBytes header, body;
    bool split = rm2k_split_header(bytes, len, &header, &body);
    CHECK(split);
    if (!split) {
        free(bytes);
        return;
    }
    CHECK(header.len == 10);
    if (header.len == 10 && header.data) {
        CHECK(memcmp(header.data, "LcfMapUnit", 10) == 0);
    }

    Rm2kCommandLists lists;
    bool lists_ok = rm2k_command_lists_init(&lists, RM2K_EVENT_SCOPE_MAP_EVENTS, body.data, body.len, 0, NULL);
    CHECK(lists_ok);

    size_t list_count = 0, command_count = 0, message_count = 0;
    Rm2kCommandList list;
    while (lists_ok && rm2k_command_lists_next(&lists, NULL, &list)) {
        list_count++;

        Rm2kEventCommands commands;
        bool cmds_ok = rm2k_event_commands_init(&commands, list.commands.data, list.commands.len, 0);
        CHECK(cmds_ok);

        Rm2kEventCommand command;
        while (cmds_ok && rm2k_event_commands_next(&commands, NULL, &command)) {
            command_count++;
            if (command.code == 10110) {
                message_count++;
                if (message_count == 1) {
                    printf(
                        "  first message: \"%.*s\"\n",
                        (int)command.string.len,
                        command.string.data ? (const char*)command.string.data : ""
                    );
                }
                /* Parameters decode on demand. */
                int32_t param = -1;
                if (command.param_count > 0) {
                    CHECK(rm2k_event_command_param(&command, 0, &param));
                }
                CHECK(!rm2k_event_command_param(&command, command.param_count, &param));
            }
        }
    }
    printf("  %zu command lists, %zu commands, %zu messages\n", list_count, command_count, message_count);
    CHECK(command_count > 0);

    /* The generic chunk walker reaches the same data by id. */
    Rm2kChunk events;
    bool found_events = rm2k_chunk_find(body.data, body.len, 0, RM2K_CHUNK_MAP_EVENTS, NULL, &events);
    CHECK(found_events);

    if (found_events) {
        Rm2kListWalker walker;
        bool walker_ok = rm2k_list_walker_init(&walker, events.data.data, events.data.len, events.offset, NULL);
        CHECK(walker_ok);
        size_t event_count = 0;
        Rm2kListItem item;
        while (walker_ok && rm2k_list_walker_next(&walker, NULL, &item)) {
            event_count++;
        }
        printf("  %zu events via the generic walker\n", event_count);
        CHECK(event_count > 0);
    }

    free(bytes);
}

static bool count_write_cb(void* ctx, const uint8_t* data, size_t len) {
    if (!ctx || (!data && len)) {
        return false;
    }
    *(size_t*)ctx += len;
    return true;
}

static void test_newer_c_exports(void) {
    /* Varint round-trip, overflow, NULLs, and truncated input. */
    uint8_t varint_buf[5] = { 0 };
    CHECK(rm2k_encode_varint(300, NULL) == 0);
    size_t encoded = rm2k_encode_varint(300, varint_buf);
    CHECK(encoded == 2 && varint_buf[0] == 0x82 && varint_buf[1] == 0x2C);
    uint32_t decoded = 0;
    CHECK(rm2k_decode_varint(varint_buf, encoded, &decoded) == 2 && decoded == 300);
    CHECK(rm2k_decode_varint(varint_buf, encoded, NULL) == 0);
    CHECK(rm2k_decode_varint(NULL, 1, &decoded) == 0);
    const uint8_t truncated[1] = { 0x80 };
    CHECK(rm2k_decode_varint(truncated, sizeof truncated, &decoded) == 0);
    const uint8_t overflow_5[5] = { 0x90, 0x80, 0x80, 0x80, 0x00 };
    decoded = 99;
    CHECK(rm2k_decode_varint(overflow_5, sizeof overflow_5, &decoded) == 5 && decoded == 0);

    /* Minimal database: setup + actor_final_level + streaming write + guards. */
    CHECK(!rm2k_database_setup(NULL, RM2K_ENGINE_R2K));
    int32_t final_level = 0;
    CHECK(!rm2k_database_actor_final_level(NULL, 0, &final_level));
    static const uint8_t minimal_ldb[] = { 11, 'L', 'c', 'f', 'D', 'a', 't', 'a', 'B', 'a', 's', 'e' };
    Rm2kError err = RM2K_ERROR_OK;
    Rm2kDatabase* db = rm2k_database_load(minimal_ldb, sizeof minimal_ldb, NULL, &err);
    CHECK(db != NULL && err == RM2K_ERROR_OK);
    if (db) {
        CHECK(!rm2k_database_setup(db, 255));
        CHECK(rm2k_database_setup(db, RM2K_ENGINE_R2K));
        CHECK(!rm2k_database_actor_final_level(db, 0, NULL));
        CHECK(!rm2k_database_actor_final_level(db, 0, &final_level));
        size_t written = 0;
        CHECK(rm2k_database_write(db, RM2K_ENGINE_R2K, false, count_write_cb, &written));
        CHECK(written >= sizeof minimal_ldb);
        rm2k_database_free(db);
    }

    /* Minimal save: gold getter/setter and NULL guards. */
    CHECK(rm2k_save_gold(NULL) == 0);
    CHECK(!rm2k_save_set_gold(NULL, 1));
    static const uint8_t minimal_lsd[] = { 11, 'L', 'c', 'f', 'S', 'a', 'v', 'e', 'D', 'a', 't', 'a' };
    Rm2kSave* save = rm2k_save_load(minimal_lsd, sizeof minimal_lsd, NULL, &err);
    CHECK(save != NULL && err == RM2K_ERROR_OK);
    if (save) {
        CHECK(rm2k_save_gold(save) == 0);
        CHECK(rm2k_save_set_gold(save, 999));
        CHECK(rm2k_save_gold(save) == 999);
        rm2k_save_free(save);
    }

    /* Minimal map with one event and one page: trigger, insert command, guards, and read params. */
    CHECK(!rm2k_map_set_page_trigger(NULL, 0, 0, 0, 0));
    CHECK(!rm2k_map_insert_command(NULL, 0, 0, 0, 10110, 0, NULL, 0, NULL, 0));
    static const uint8_t minimal_lmu[] = {
        10,   'L',  'c', 'f', 'M', 'a', 'p', 'U', 'n', 'i', 't', 0x51, 0x07, /* map.events chunk (len 7) */
        0x01, /* 1 event */
        0x01, /* event id 1 */
        0x05, 0x03, /* event.pages chunk (len 3) */
        0x01, /* 1 page */
        0x01, /* page id 1 */
        0x00, /* end of page */
        0x00, /* end of event */
        0x00 /* end of map */
    };
    Rm2kMap* map = rm2k_map_load(minimal_lmu, sizeof minimal_lmu, NULL, &err);
    CHECK(map != NULL && err == RM2K_ERROR_OK);
    if (map) {
        static const int32_t params[2] = { 7, 42 };
        CHECK(rm2k_map_set_page_trigger(map, 0, 0, 0, 0));
        CHECK(!rm2k_map_insert_command(map, 0, 0, 0, 0, 0, NULL, 0, NULL, 0));
        CHECK(!rm2k_map_insert_command(map, 0, 0, 0, 10110, 0, NULL, 1, NULL, 0));
        CHECK(!rm2k_map_insert_command(map, 0, 0, 0, 10110, 0, NULL, 0, NULL, 1));
        CHECK(rm2k_map_insert_command(map, 0, 0, 0, 10110, 0, (const uint8_t*)"Hi", 2, params, 2));
        size_t saved_len = 0;
        uint8_t* saved = rm2k_map_save(map, RM2K_ENGINE_R2K, false, &saved_len);
        CHECK(saved != NULL && saved_len > 0);
        if (saved) {
            Rm2kBytes hdr, body;
            Rm2kCommandLists lists;
            Rm2kCommandList list;
            Rm2kEventCommands cmds;
            Rm2kEventCommand cmd;
            bool ok = rm2k_split_header(saved, saved_len, &hdr, &body) &&
                      rm2k_command_lists_init(&lists, RM2K_EVENT_SCOPE_MAP_EVENTS, body.data, body.len, 0, NULL) &&
                      rm2k_command_lists_next(&lists, NULL, &list) &&
                      rm2k_event_commands_init(&cmds, list.commands.data, list.commands.len, list.offset) &&
                      rm2k_event_commands_next(&cmds, NULL, &cmd);
            CHECK(ok);
            if (ok) {
                int32_t out[4] = { 0 };
                size_t n = rm2k_event_command_params(&cmd, out, 4);
                CHECK(n == 2 && out[0] == 7 && out[1] == 42);
            }
            rm2k_buffer_free(saved, saved_len);
        }
        rm2k_map_free(map);
    }
}

int main(int argc, char** argv) {
    CHECK(!rm2k_set_allocator(NULL, NULL));
    CHECK(!rm2k_set_allocator(test_alloc, NULL));
    CHECK(!rm2k_set_allocator(NULL, test_free));
    CHECK(rm2k_set_allocator(test_alloc, test_free));
    CHECK(!rm2k_set_allocator(test_alloc, test_free));
    printf("rm2k C API tests\n\n");

    printf("standalone:\n");
    test_null_arguments_are_rejected();
    test_truncated_input_is_an_error_not_a_crash();
    test_diagnostic_names();
    test_chunk_ids_are_exported();
    test_engine_follows_the_ldb_id();
    test_split_header_and_chunks();
    test_overrun_chunk_is_cut_short_and_reported();
    test_list_walker_yields_each_element();
    test_newer_c_exports();

    if (argc > 1) {
        char path[1024];

        snprintf(path, sizeof path, "%s/RPG_RT.ldb", argv[1]);
        printf("\ndatabase (%s):\n", path);
        test_database_round_trip(path);

        /* Scan a handful of maps: the first one is often a title screen with no
         * dialogue, and the message/parameter paths are the ones worth exercising.
         */
        printf("\nzero-copy walk:\n");
        for (int i = 1; i <= 8; i++) {
            snprintf(path, sizeof path, "%s/Map%04d.lmu", argv[1], i);
            FILE* probe = fopen(path, "rb");
            if (!probe) {
                continue;
            }
            fclose(probe);
            printf("  -- Map%04d.lmu\n", i);
            test_zero_copy_walk(path);
        }
    } else {
        printf("\n(pass a game directory to run the file-backed tests)\n");
    }

    printf("\n%d checks, %d failures\n", checks, failures);
    return failures == 0 ? 0 : 1;
}
