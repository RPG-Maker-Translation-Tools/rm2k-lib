"""Insert a Show Message command into the first page of a map's first event."""

import sys
from pathlib import Path

import rm2k
from rm2k.rpg import EventPageTrigger


SHOW_MESSAGE = 10110

if len(sys.argv) != 3:
    sys.exit("usage: add_message.py <Map0001.lmu> <output>")
source, output = Path(sys.argv[1]), Path(sys.argv[2])

engine = rm2k.Database.load(source.with_name("RPG_RT.ldb").read_bytes()).engine
level = rm2k.Map.load(source.read_bytes())
if not level.events or not level.events[0].pages:
    sys.exit("No event pages in map")
page = level.events[0].pages[0]
page.trigger = EventPageTrigger.ACTION
page.condition.flags.switch_a = True
page.condition.switch_a_id = 7
page.event_commands.insert(0, rm2k.EventCommand(code=SHOW_MESSAGE, string=b"Welcome!"))
with open(output, "xb") as file:
    level.dump(file, engine, preserve_header=True)
