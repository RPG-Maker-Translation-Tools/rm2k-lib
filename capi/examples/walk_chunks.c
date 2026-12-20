/* List the top-level fields of a database, map or save without building a model.
 *
 * walk_chunks <file.ldb|lmu|lsd> */

#include "files.h"

#include <rm2k/rm2k.h>

int main(int argc, char** argv) {
    if (argc != 2) {
        fprintf(stderr, "Usage: walk_chunks <file.ldb|lmu|lsd>\n");
        return 2;
    }
    size_t size = 0;
    uint8_t* bytes = read_file(argv[1], &size);
    Rm2kBytes header, body;
    Rm2kChunkIter fields;
    bool ok = bytes && rm2k_split_header(bytes, size, &header, &body) &&
              rm2k_chunk_iter_init(&fields, body.data, body.len, 0);
    if (ok) {
        printf("%.*s\n", (int)header.len, header.data ? (const char*)header.data : "");
        Rm2kChunk field;
        while (rm2k_chunk_iter_next(&fields, NULL, &field))
            printf("field 0x%02x: %zu bytes\n", (unsigned)field.id, field.data.len);
    } else {
        fprintf(stderr, "Cannot read the file\n");
    }
    free(bytes);
    return ok ? 0 : 1;
}
