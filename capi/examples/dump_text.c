/* Print every message and choice in map files. Strings are raw bytes, since LCF records no encoding.
 *
 * dump_text <Map0001.lmu>... */

#include "files.h"

#include <rm2k/rm2k.h>

static void print_escaped(Rm2kBytes text) {
    for (size_t index = 0; index < text.len; index++) {
        uint8_t byte = text.data[index];
        if (byte == '\\')
            fputs("\\\\", stdout);
        else if (byte >= 0x20 && byte <= 0x7E)
            putchar(byte);
        else
            printf("\\x%02x", byte);
    }
}

static bool dump_map(const char* path, size_t* total) {
    size_t size = 0;
    uint8_t* bytes = read_file(path, &size);
    Rm2kBytes header, body;
    Rm2kCommandLists lists;
    if (!bytes || !rm2k_split_header(bytes, size, &header, &body) ||
        !rm2k_command_lists_init(
            &lists,
            RM2K_EVENT_SCOPE_MAP_EVENTS,
            body.data,
            body.len,
            body.data ? (uint32_t)(body.data - bytes) : (uint32_t)size,
            NULL
        )) {
        fprintf(stderr, "Cannot read %s\n", path);
        free(bytes);
        return false;
    }

    Rm2kCommandList list;
    while (rm2k_command_lists_next(&lists, NULL, &list)) {
        Rm2kEventCommands commands;
        Rm2kEventCommand command;
        if (!rm2k_event_commands_init(&commands, list.commands.data, list.commands.len, list.offset))
            continue;
        while (rm2k_event_commands_next(&commands, NULL, &command)) {
            /* Show Message, its continuation lines and choice options. */
            const char* kind = command.code == 10110   ? "msg"
                               : command.code == 20110 ? "  +"
                               : command.code == 20140 ? "opt"
                                                       : NULL;
            if (!kind)
                continue;
            printf("%s:%d:%d %s ", path, list.owner_id, list.page_id, kind);
            print_escaped(command.string);
            putchar('\n');
            (*total)++;
        }
    }
    free(bytes);
    return true;
}

int main(int argc, char** argv) {
    if (argc < 2) {
        fprintf(stderr, "Usage: dump_text <Map0001.lmu>...\n");
        return 2;
    }
    size_t total = 0;
    bool ok = true;
    for (int index = 1; index < argc; index++) {
        if (!dump_map(argv[index], &total))
            ok = false;
    }
    fprintf(stderr, "%zu strings\n", total);
    return ok ? 0 : 1;
}
