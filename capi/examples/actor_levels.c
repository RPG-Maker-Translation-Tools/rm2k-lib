/* Load a database, resolve the actor defaults and print each actor's level cap.
 *
 * actor_levels <RPG_RT.ldb> */

#include "files.h"

#include <rm2k/rm2k.h>

int main(int argc, char** argv) {
    if (argc != 2) {
        fprintf(stderr, "Usage: actor_levels <RPG_RT.ldb>\n");
        return 2;
    }
    size_t size = 0;
    uint8_t* bytes = read_file(argv[1], &size);
    Rm2kDatabase* database = bytes ? rm2k_database_load(bytes, size, NULL, NULL) : NULL;
    free(bytes);
    if (!database) {
        fprintf(stderr, "Cannot load the database\n");
        return 1;
    }
    /* Fills in the defaults RPG_RT applies after loading. Do not save the result for a byte-exact edit. */
    rm2k_database_setup(database, rm2k_database_engine(database));
    for (size_t index = 0; index < rm2k_database_list_len(database, RM2K_DB_LIST_ACTORS); index++) {
        Rm2kNamed actor;
        int32_t level = 0;
        if (rm2k_database_list_get(database, RM2K_DB_LIST_ACTORS, index, &actor) &&
            rm2k_database_actor_final_level(database, index, &level))
            printf(
                "%.*s: up to level %d\n",
                (int)actor.name.len,
                actor.name.data ? (const char*)actor.name.data : "",
                level
            );
    }
    rm2k_database_free(database);
    return 0;
}
