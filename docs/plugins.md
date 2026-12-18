# Writing a curse plugin

A plugin is any executable named `curs3d-curse-<name>` found on `PATH`,
written in any language. Plugins let you add curses without rebuilding
curs3d.

> **Plugins are arbitrary code.** curs3d only runs a plugin when you
> explicitly enable it with `--curse <name>`. Nothing is discovered-and-run
> behind your back.

A complete working example lives at
[`examples/plugins/curs3d-curse-tz`](../examples/plugins/curs3d-curse-tz)
(Python, no dependencies).

## Protocol (version 1)

### `curs3d-curse-<name> info`

Print one JSON object to stdout and exit 0:

```json
{
  "name": "tz",
  "description": "runs with TZ=Pacific/Kiritimati (UTC+14); fails if the command breaks",
  "protocol_version": 1
}
```

`protocol_version` must be `1`. If the JSON is invalid or the version
mismatches, `curs3d list` marks the plugin as broken and `--curse <name>`
exits with code 2.

### `curs3d-curse-<name> run --dir <copy> --baseline <file.json> --timeout <secs> -- <command...>`

Run `<command>` inside `<copy>` (a fresh copy of the user's directory that
curs3d prepared for you — the real directory is never passed) and print one
JSON verdict object to stdout:

```json
{
  "status": "pass" | "fail" | "skipped",
  "evidence": ["one or more human-readable strings describing what broke"],
  "note": "optional: why skipped, or non-fatal remarks",
  "reproduce": "optional: the command to reproduce the failure"
}
```

`<file.json>` is the recorded baseline run:

```json
{
  "exit_code": 0,
  "duration_ms": 41,
  "before":  { "files": { "tasks.json": { "size": 2, "hash": "..." } } },
  "after":   { "files": { "tasks.json": { "size": 50, "hash": "..." } } },
  "written_files": ["tasks.json"]
}
```

Only `status` is required; every other field is optional.

### Rules curs3d enforces

- **Fresh copy, every run**: curs3d creates the copy, points `HOME` and
  `TMPDIR` inside it, and hands you `--dir`. Run the command with that as
  its working directory.
- **Timeout**: curs3d kills your plugin after `--timeout` seconds (and
  reports a curs3d error, exit code 2). Enforce the timeout on the command
  yourself too, so you can return a verdict instead of being killed.
- **Exit 0 = verdict accepted; non-zero = curs3d error** (exit code 2).
  Do your error reporting inside the JSON, not via exit codes.
- **stdout must be exactly the verdict JSON.** Diagnostics go to stderr.
- **A `fail` verdict with no `evidence` is rejected** (curs3d exits 2):
  never report a failure without evidence.

### Discovery and listing

- `curs3d list` shows built-in curses plus every executable matching
  `curs3d-curse-*` on `PATH` (first `PATH` hit wins per name).
- `--curse <name>` runs a built-in of that name if one exists, otherwise
  the discovered plugin.

## Tips

- Respect `--dir`: the command must run *inside* the copy you were given,
  or the baseline comparison is meaningless.
- Read `baseline.json`'s `exit_code` before failing a command that merely
  exits non-zero in the baseline too.
- Use the `reproduce` field to give users a one-liner, including any
  environment your curse set (e.g. `TZ=Pacific/Kiritimati mycommand`).
