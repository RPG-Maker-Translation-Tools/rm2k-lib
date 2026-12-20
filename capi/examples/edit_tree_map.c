/* Rename the starting map in the map tree. The replacement is padded or cut to the existing name's length,
 * so every enclosing length stays right.
 *
 * edit_tree_map <RPG_RT.lmt> <output> */

#include "files.h"

#include <rm2k/rm2k.h>

#include <string.h>

static bool read_varint(const uint8_t** cursor, const uint8_t* end, uint32_t* out) {
    size_t consumed = rm2k_decode_varint(*cursor, (size_t)(end - *cursor), out);
    if (!consumed)
        return false;
    *cursor += consumed;
    return true;
}

/* The tree is not a chunk stream: the map list, the tree order, the active node, then the start positions. */
static bool starting_map(Rm2kBytes body, uint32_t* id) {
    if (!body.data)
        return false;
    Rm2kListWalker walker;
    Rm2kListItem map;
    if (!rm2k_list_walker_init(&walker, body.data, body.len, 0, NULL))
        return false;
    const uint8_t* cursor = NULL;
    while (rm2k_list_walker_next(&walker, NULL, &map)) {
        if (map.body.data)
            cursor = map.body.data + map.body.len;
        else if (map.offset <= body.len)
            cursor = body.data + map.offset;
    }
    if (!cursor)
        return false;
    const uint8_t* end = body.data + body.len;
    uint32_t count = 0, ignored = 0;
    if (!read_varint(&cursor, end, &count))
        return false;
    for (; count; count--) {
        if (!read_varint(&cursor, end, &ignored))
            return false;
    }
    if (!read_varint(&cursor, end, &ignored))
        return false;

    Rm2kChunk start;
    if (!rm2k_chunk_find(cursor, (size_t)(end - cursor), 0, 1, NULL, &start))
        return false;
    if (!start.data.data || !start.data.len)
        return false;
    return rm2k_decode_varint(start.data.data, start.data.len, id) != 0;
}

static bool rename_map(uint8_t* bytes, size_t size) {
    Rm2kBytes header, body;
    Rm2kListWalker walker;
    Rm2kListItem map;
    uint32_t start;
    if (!rm2k_split_header(bytes, size, &header, &body) || !starting_map(body, &start) ||
        !rm2k_list_walker_init(&walker, body.data, body.len, 0, NULL))
        return false;
    while (rm2k_list_walker_next(&walker, NULL, &map)) {
        Rm2kChunk name;
        if ((uint32_t)map.id != start)
            continue;
        if (!rm2k_chunk_find(map.body.data, map.body.len, 0, 1, NULL, &name) || !name.data.len)
            return false;
        const char replacement[] = "Home";
        uint8_t* target = bytes + (name.data.data - bytes);
        memset(target, ' ', name.data.len);
        memcpy(target, replacement, name.data.len < sizeof replacement - 1 ? name.data.len : sizeof replacement - 1);
        printf("Map %d is now %.*s\n", map.id, (int)name.data.len, (const char*)target);
        return true;
    }
    return false;
}

int main(int argc, char** argv) {
    if (argc != 3) {
        fprintf(stderr, "Usage: edit_tree_map <RPG_RT.lmt> <output>\n");
        return 2;
    }
    size_t size = 0;
    uint8_t* bytes = read_file(argv[1], &size);
    bool ok = bytes && rename_map(bytes, size) && save_new(argv[2], bytes, size);
    if (!ok)
        fprintf(stderr, "Expected a map tree with a named starting map and a new output path\n");
    free(bytes);
    return ok ? 0 : 1;
}
