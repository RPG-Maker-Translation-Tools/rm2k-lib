#include <rm2k/rm2k.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint8_t* read_file(const char* path, size_t* size) {
    FILE* file = fopen(path, "rb");
    if (!file)
        return NULL;
    long length = fseek(file, 0, SEEK_END) == 0 ? ftell(file) : -1;
    uint8_t* bytes = NULL;
    if (length > 0 && fseek(file, 0, SEEK_SET) == 0) {
        *size = (size_t)length;
        bytes = malloc(*size);
        if (bytes && fread(bytes, 1, *size, file) != *size) {
            free(bytes);
            bytes = NULL;
        }
    }
    fclose(file);
    return bytes;
}

static bool save(const char* path, const uint8_t* bytes, size_t size) {
    FILE* file = fopen(path, "wbx");
    if (!file)
        return false;
    bool ok = !size || fwrite(bytes, 1, size, file) == size;
    return fclose(file) == 0 && ok;
}

static bool rename_actor(uint8_t* bytes, size_t size) {
    Rm2kBytes header, body;
    Rm2kChunk actors, name;
    Rm2kListWalker walker;
    Rm2kListItem actor;
    // LDB field 11 contains actors. Field 1 of each actor is the name.
    if (!rm2k_split_header(bytes, size, &header, &body) ||
        !rm2k_chunk_find(body.data, body.len, 0, 11, NULL, &actors) ||
        !rm2k_list_walker_init(&walker, actors.data.data, actors.data.len, 0, NULL) ||
        !rm2k_list_walker_next(&walker, NULL, &actor) ||
        !rm2k_chunk_find(actor.body.data, actor.body.len, 0, 1, NULL, &name) || !name.data.len)
        return false;

    // Preserve every enclosing length by padding or shortening the ASCII replacement.
    const char replacement[] = "Hero";
    uint8_t* start = bytes + (name.data.data - bytes);
    memset(start, ' ', name.data.len);
    memcpy(start, replacement, name.data.len < sizeof replacement - 1 ? name.data.len : sizeof replacement - 1);
    printf("Renamed actor %d\n", actor.id);
    return true;
}

int main(int argc, char** argv) {
    if (argc != 3) {
        fprintf(stderr, "Usage: basic RPG_RT.ldb edited.ldb\n");
        return 2;
    }
    size_t size;
    uint8_t* bytes = read_file(argv[1], &size);
    Rm2kDatabase* db = bytes && rename_actor(bytes, size) ? rm2k_database_load(bytes, size, NULL, NULL) : NULL;
    if (!db) {
        fprintf(stderr, "Expected a database with a named actor\n");
        free(bytes);
        return 1;
    }
    size_t length = 0;
    uint8_t* edited = rm2k_database_save(db, rm2k_database_engine(db), true, &length);
    rm2k_database_free(db);
    free(bytes);
    Rm2kDatabase* copy = edited ? rm2k_database_load(edited, length, NULL, NULL) : NULL;
    bool ok = copy && save(argv[2], edited, length);
    if (copy)
        rm2k_database_free(copy);
    if (edited)
        rm2k_buffer_free(edited, length);
    if (!ok)
        fprintf(stderr, "Cannot serialize or create output\n");
    return ok ? 0 : 1;
}
