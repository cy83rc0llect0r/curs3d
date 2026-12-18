#!/usr/bin/env node
// Thin launcher: runs the real curs3d binary that install.js downloaded.
"use strict";

const path = require("path");
const fs = require("fs");
const { spawn } = require("child_process");

const bin = path.join(__dirname, "curs3d");
if (!fs.existsSync(bin)) {
  console.error("curs3d: binary not found. Reinstall with `npm install -g curs3d` (Linux x64/arm64 only).");
  process.exit(1);
}

const child = spawn(bin, process.argv.slice(2), { stdio: "inherit" });
for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"]) {
  process.on(sig, () => child.kill(sig));
}
child.on("exit", (code, signal) => {
  if (signal) process.kill(process.pid, signal);
  else process.exit(code === null ? 1 : code);
});
child.on("error", (e) => {
  console.error(`curs3d: ${e.message}`);
  process.exit(1);
});
