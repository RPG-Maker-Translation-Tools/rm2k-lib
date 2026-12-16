/* Write a database straight to a file, without building it in memory first.
 *
 * stream_save <RPG_RT.ldb> <output> */

#include "files.h"

#include <rm2k/rm2k.h>

static bool write_to_file(void* file, const uint8_t* data, size_t len) {
    return fwrite(data, 1, len, file) == len;
}

int main(int argc, char** argv) {
    if (argc != 3) {
        fprintf(stderr, "Usage: stream_save <RPG_RT.ldb> <output>\n");
        return 2;
    }
    size_t size = 0;
    uint8_t* bytes = read_file(argv[1], &size);
    Rm2kDatabase* database = bytes ? rm2k_database_load(bytes, size, NULL, NULL) : NULL;
    free(bytes);
    FILE* out = database ? fopen(argv[2], "wbx") : NULL;
    bool ok = out && rm2k_database_write(database, rm2k_database_engine(database), true, write_to_file, out);
    if (out && fclose(out) != 0)
        ok = false;
    if (!ok)
        fprintf(stderr, "Expected a database and a new output path\n");
    rm2k_database_free(database);
    return ok ? 0 : 1;
}
