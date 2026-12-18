#!/usr/bin/env python3
"""Fixed todo list manager: rewrites tasks.json atomically.

Same program as todo.py, but save() writes to a temp file and uses
os.replace() (an atomic rename on POSIX), so tasks.json is either the old
version or the new one — never empty or half-written. Run:

    curs3d --trials 50 -- python3 todo_fixed.py add "buy milk"

It must PASS every curse (atomic write for kill, flock for twins).
"""

import fcntl
import json
import os
import sys
import tempfile
import time

TASKS = "tasks.json"


def load():
    try:
        with open(TASKS) as f:
            return json.load(f)
    except FileNotFoundError:
        return []


def save(tasks):
    # FIXED: write to a temp file in the same directory, then atomically
    # rename over tasks.json. A crash at any point leaves either the old
    # or the new complete file (and at worst a leftover .tmp- file, which
    # is inert).
    fd, tmp = tempfile.mkstemp(dir=".", prefix=".tasks-", suffix=".tmp")
    try:
        with os.fdopen(fd, "w") as f:
            json.dump(tasks, f, indent=2)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, TASKS)
    finally:
        if os.path.exists(tmp):
            os.unlink(tmp)


def main():
    # FIXED: hold an exclusive lock for the whole read-modify-write.
    with open(".tasks.lock", "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        tasks = load()
        time.sleep(0.05)
        if len(sys.argv) >= 3 and sys.argv[1] == "add":
            tasks.append({"title": sys.argv[2], "done": False})
        save(tasks)
    print(f"{len(tasks)} task(s)")


if __name__ == "__main__":
    main()
