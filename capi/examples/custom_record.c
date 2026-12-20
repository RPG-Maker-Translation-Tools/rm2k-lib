/* Build a record of two compressed integers by hand, read its fields back and check them.
 *
 * custom_record */

#include <rm2k/rm2k.h>

#include <stdio.h>

/* A field is its chunk id, its length and its value, each a compressed integer. */
static size_t write_field(uint8_t* out, uint32_t id, uint32_t value) {
    uint8_t encoded[RM2K_MAX_VARINT_LEN];
    size_t len = rm2k_encode_varint(value, encoded);
    size_t at = rm2k_encode_varint(id, out);
    at += rm2k_encode_varint((uint32_t)len, out + at);
    for (size_t index = 0; index < len; index++)
        out[at + index] = encoded[index];
    return at + len;
}

int main(void) {
    uint8_t bytes[2 * 3 * RM2K_MAX_VARINT_LEN + 1];
    /* The position (300, 0). Field 1 is x; y keeps its default, so it is left out. */
    size_t len = write_field(bytes, 1, 300);
    /* A zero chunk ID ends a record. */
    bytes[len++] = 0;

    Rm2kChunkIter fields;
    Rm2kChunk field;
    uint32_t x = 0, y = 0;
    if (!rm2k_chunk_iter_init(&fields, bytes, len, 0))
        return 1;
    while (rm2k_chunk_iter_next(&fields, NULL, &field))
        rm2k_decode_varint(field.data.data, field.data.len, field.id == 1 ? &x : &y);

    for (size_t index = 0; index < len; index++)
        printf("%02x ", bytes[index]);
    printf("\nx = %u, y = %u\n", x, y);
    return x == 300 && y == 0 ? 0 : 1;
}
