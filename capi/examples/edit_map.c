/* Rename the first event of a map. The replacement is padded or cut to the existing name's length, so
 * every enclosing length stays right.
 *
 * edit_map <Map0001.lmu> <output> */

#include "files.h"

#include <rm2k/rm2k.h>

#include <string.h>

static bool rename_event(uint8_t* bytes, size_t size) {
    Rm2kBytes header, body;
    Rm2kChunk events, name;
    Rm2kListWalker walker;
    Rm2kListItem event;
    /* Field 1 of each event is the name. */
    if (!rm2k_split_header(bytes, size, &header, &body) ||
        !rm2k_chunk_find(body.data, body.len, 0, RM2K_CHUNK_MAP_EVENTS, NULL, &events) ||
        !rm2k_list_walker_init(&walker, events.data.data, events.data.len, 0, NULL) ||
        !rm2k_list_walker_next(&walker, NULL, &event) ||
        !rm2k_chunk_find(event.body.data, event.body.len, 0, 1, NULL, &name) || !name.data.len)
        return false;

    const char replacement[] = "Entrance";
    uint8_t* start = bytes + (name.data.data - bytes);
    memset(start, ' ', name.data.len);
    memcpy(start, replacement, name.data.len < sizeof replacement - 1 ? name.data.len : sizeof replacement - 1);
    printf("Event %d is now %.*s\n", event.id, (int)name.data.len, (const char*)start);
    return true;
}

int main(int argc, char** argv) {
    if (argc != 3) {
        fprintf(stderr, "Usage: edit_map <Map0001.lmu> <output>\n");
        return 2;
    }
    size_t size = 0;
    uint8_t* bytes = read_file(argv[1], &size);
    bool ok = bytes && rename_event(bytes, size) && save_new(argv[2], bytes, size);
    if (!ok)
        fprintf(stderr, "Expected a map with a named event and a new output path\n");
    free(bytes);
    return ok ? 0 : 1;
}
