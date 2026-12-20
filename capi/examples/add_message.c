/* Insert a Show Message command into the first page of a map's first event. The engine comes from the
 * `RPG_RT.ldb` beside the map.
 *
 * add_message <Map0001.lmu> <output> */

#include "files.h"

#include <rm2k/rm2k.h>

#define SHOW_MESSAGE 10110

int main(int argc, char** argv) {
    if (argc != 3) {
        fprintf(stderr, "Usage: add_message <Map0001.lmu> <output>\n");
        return 2;
    }
    uint8_t engine = 0;
    size_t size = 0;
    uint8_t* bytes = engine_beside(argv[1], &engine) ? read_file(argv[1], &size) : NULL;
    Rm2kMap* map = bytes ? rm2k_map_load(bytes, size, NULL, NULL) : NULL;
    free(bytes);

    const char text[] = "Welcome!";
    size_t length = 0;
    uint8_t* edited = NULL;
    if (map && rm2k_map_set_page_trigger(map, 0, 0, 0, 7) &&
        rm2k_map_insert_command(map, 0, 0, 0, SHOW_MESSAGE, 0, (const uint8_t*)text, sizeof text - 1, NULL, 0))
        edited = rm2k_map_save(map, engine, true, &length);
    bool ok = edited && save_new(argv[2], edited, length);
    if (!ok)
        fprintf(stderr, "Expected a map with an event page, its RPG_RT.ldb and a new output path\n");
    rm2k_buffer_free(edited, length);
    rm2k_map_free(map);
    return ok ? 0 : 1;
}
