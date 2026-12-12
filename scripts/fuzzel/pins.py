"""pins.py <cache> <old-cache> <pins.json>: keeps the pinned apps at the top
of fuzzel's launch counts, first pin highest. Lines are "<id>|<count>".
Moves the old cache over the first time."""
import json
import os
import shutil
import sys
from pathlib import Path

# above any real launch count, so pins stay on top between rebuilds; GAP
# apart, so launching a pin (fuzzel adds 1) doesn't pass the one above it
TOP = 1_000_000
GAP = 10_000

cache, old, pins = Path(sys.argv[1]), Path(sys.argv[2]), json.loads(Path(sys.argv[3]).read_text())
cache.parent.mkdir(parents=True, exist_ok=True)
if not cache.exists() and old.is_file():
    shutil.copyfile(old, cache)

counts = {}
if cache.exists():
    for line in cache.read_text(errors="replace").splitlines():
        name, sep, n = line.rpartition("|")
        if sep and n.isdigit():
            counts[name] = int(n)

# a pin removed from the list goes back to a normal count
wanted = {p.removesuffix(".desktop") for p in pins}
for name, n in list(counts.items()):
    if n >= TOP // 2 and name.removesuffix(".desktop") not in wanted:
        counts[name] = 1
for i, pin in enumerate(pins):
    # fuzzel's id is the desktop file's name, with or without ".desktop"
    # depending on the version: use whichever it already wrote, else both
    base = pin.removesuffix(".desktop")
    names = [n for n in (base, base + ".desktop") if n in counts] or [base, base + ".desktop"]
    for name in names:
        counts[name] = TOP - i * GAP

text = "".join(f"{k}|{v}\n" for k, v in counts.items())
if not cache.exists() or cache.read_text(errors="replace") != text:
    tmp = cache.with_name(cache.name + ".tmp")
    tmp.write_text(text)
    os.replace(tmp, cache)
