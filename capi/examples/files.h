/* File helpers shared by the examples. */
#include <rm2k/rm2k.h>

#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The whole file, or NULL if it cannot be read or is empty. Release it with free(). */
static inline uint8_t* read_file(const char* path, size_t* size) {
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

/* Writes a new file, never replacing one. */
static inline bool save_new(const char* path, const uint8_t* bytes, size_t size) {
    FILE* file = fopen(path, "wbx");
    if (!file)
        return false;
    bool ok = !size || fwrite(bytes, 1, size, file) == size;
    return fclose(file) == 0 && ok;
}

/* The engine of the `RPG_RT.ldb` beside `path`. Include <rm2k/rm2k.h> first. */
static inline bool engine_beside(const char* path, uint8_t* engine) {
    const char* slash = strrchr(path, '/');
    const char* backslash = strrchr(path, '\\');
    if (backslash && (!slash || backslash > slash))
        slash = backslash;
    char name[4096];
    int n = snprintf(name, sizeof name, "%.*sRPG_RT.ldb", slash ? (int)(slash - path + 1) : 0, path);
    if (n < 0 || (size_t)n >= sizeof name)
        return false;
    size_t size = 0;
    uint8_t* bytes = read_file(name, &size);
    Rm2kDatabase* database = bytes ? rm2k_database_load(bytes, size, NULL, NULL) : NULL;
    free(bytes);
    if (!database)
        return false;
    *engine = (uint8_t)rm2k_database_engine(database);
    rm2k_database_free(database);
    return true;
}
