# Security policy

## What curs3d is not

curs3d is **not a security sandbox**. It copies the current directory and
runs your command there, but absolute paths, network calls, databases and
anything else outside that directory still reach the real world. Only run
commands you trust and that are safe to repeat.

## Plugins are arbitrary code

A plugin is any executable named `curs3d-curse-<name>` on your `PATH`. It
runs with your permissions. curs3d never runs a plugin unless you enable it
with `--curse <name>`, but once you do, treat it like any program you
install: read it first.

## Reporting a vulnerability

Please report security problems privately, not in a public issue. Use
GitHub's "Report a vulnerability" button on the Security tab of the
repository. Include the version (`curs3d --version`), what you did and what
you expected.

You will get an answer as soon as a maintainer can read it.
