/* Set the party's gold in a save. The engine comes from the `RPG_RT.ldb` beside it.
 *
 * edit_save <Save01.lsd> <output> */

#include "files.h"

#include <rm2k/rm2k.h>

int main(int argc, char** argv) {
    if (argc != 3) {
        fprintf(stderr, "Usage: edit_save <Save01.lsd> <output>\n");
        return 2;
    }
    uint8_t engine = 0;
    size_t size = 0;
    uint8_t* bytes = engine_beside(argv[1], &engine) ? read_file(argv[1], &size) : NULL;
    Rm2kSave* save = bytes ? rm2k_save_load(bytes, size, NULL, NULL) : NULL;
    free(bytes);

    size_t length = 0;
    uint8_t* edited = NULL;
    if (rm2k_save_set_gold(save, 500))
        edited = rm2k_save_save(save, engine, true, &length);
    Rm2kSave* copy = edited ? rm2k_save_load(edited, length, NULL, NULL) : NULL;
    bool ok = copy && rm2k_save_gold(copy) == 500 && save_new(argv[2], edited, length);
    if (!ok)
        fprintf(stderr, "Expected a save, its RPG_RT.ldb and a new output path\n");
    rm2k_save_free(copy);
    rm2k_buffer_free(edited, length);
    rm2k_save_free(save);
    return ok ? 0 : 1;
}
