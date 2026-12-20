/* Load each file, save it back and report whether the bytes match. The database gives the engine.
 *
 * fixture_check <RPG_RT.ldb> <file.lmu|lmt|lsd>... */

#include "files.h"

#include <rm2k/rm2k.h>

#include <ctype.h>
#include <string.h>

static bool has_extension(const char* path, const char* extension) {
    size_t length = strlen(path);
    if (length < 4 || path[length - 4] != '.')
        return false;
    for (size_t index = 0; index < 3; index++)
        if (tolower((unsigned char)path[length - 3 + index]) != extension[index])
            return false;
    return true;
}

/* Saved bytes, or NULL if the file cannot be read. Release with rm2k_buffer_free. */
static uint8_t* resave(const char* path, const uint8_t* bytes, size_t size, uint8_t engine, size_t* length) {
    uint8_t* out = NULL;
    if (has_extension(path, "ldb")) {
        Rm2kDatabase* db = rm2k_database_load(bytes, size, NULL, NULL);
        out = db ? rm2k_database_save(db, engine, true, length) : NULL;
        rm2k_database_free(db);
    } else if (has_extension(path, "lmu")) {
        Rm2kMap* map = rm2k_map_load(bytes, size, NULL, NULL);
        out = map ? rm2k_map_save(map, engine, true, length) : NULL;
        rm2k_map_free(map);
    } else if (has_extension(path, "lmt")) {
        Rm2kTreeMap* tree = rm2k_tree_map_load(bytes, size, NULL, NULL);
        out = tree ? rm2k_tree_map_save(tree, engine, true, length) : NULL;
        rm2k_tree_map_free(tree);
    } else if (has_extension(path, "lsd")) {
        Rm2kSave* save = rm2k_save_load(bytes, size, NULL, NULL);
        out = save ? rm2k_save_save(save, engine, true, length) : NULL;
        rm2k_save_free(save);
    }
    return out;
}

int main(int argc, char** argv) {
    if (argc < 2) {
        fprintf(stderr, "Usage: fixture_check <RPG_RT.ldb> <file.lmu|lmt|lsd>...\n");
        return 2;
    }
    size_t size = 0;
    uint8_t* bytes = read_file(argv[1], &size);
    Rm2kDatabase* db = bytes ? rm2k_database_load(bytes, size, NULL, NULL) : NULL;
    free(bytes);
    if (!db) {
        fprintf(stderr, "Cannot read the database\n");
        return 1;
    }
    uint8_t engine = (uint8_t)rm2k_database_engine(db);
    rm2k_database_free(db);

    int exact = 0, differs = 0, failed = 0;
    for (int index = 1; index < argc; index++) {
        size_t length = 0;
        bytes = read_file(argv[index], &size);
        uint8_t* out = bytes ? resave(argv[index], bytes, size, engine, &length) : NULL;
        if (!out) {
            failed++;
            printf("FAILED  %s\n", argv[index]);
        } else if (length == size && memcmp(out, bytes, size) == 0) {
            exact++;
            printf("EXACT   %s\n", argv[index]);
        } else {
            differs++;
            printf("DIFFERS %s\n", argv[index]);
        }
        if (out)
            rm2k_buffer_free(out, length);
        free(bytes);
    }
    printf("\n%d exact, %d differ, %d failed\n", exact, differs, failed);
    return differs || failed ? 1 : 0;
}
