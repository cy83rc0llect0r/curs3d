#!/usr/bin/env python3
"""Broken todo list manager: rewrites tasks.json NON-atomically.

This is the demo target for curs3d's kill curse. The file is truncated on
open() and only filled in later, so a crash between the two leaves an empty
or half-written tasks.json. Run:

    curs3d --trials 50 -- python3 todo.py add "buy milk"

It must FAIL the kill curse (non-atomic write) and the twins curse (lost
update when two copies run at once).
"""

import json
import sys
import time

TASKS = "tasks.json"


def load():
    try:
        with open(TASKS) as f:
            return json.load(f)
    except FileNotFoundError:
        return []


def save(tasks):
    # BROKEN: truncate-on-open, then write. A crash in between (SIGKILL,
    # power loss, OOM) leaves tasks.json empty or partially written.
    with open(TASKS, "w") as f:
        json.dump(tasks, f, indent=2)


def main():
    tasks = load()
    time.sleep(0.05)  # BROKEN: read-modify-write with no lock; two runs at once lose an update
    if len(sys.argv) >= 3 and sys.argv[1] == "add":
        tasks.append({"title": sys.argv[2], "done": False})
    save(tasks)
    print(f"{len(tasks)} task(s)")


if __name__ == "__main__":
    main()
