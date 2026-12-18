#!/usr/bin/env node
// Downloads the curs3d binary for this machine from the GitHub Release that
// matches this package's version, verifies its SHA-256, and unpacks it into
// ./bin/. No dependencies beyond Node's standard library and `tar`.
"use strict";

const fs = require("fs");
const path = require("path");
const https = require("https");
const http = require("http");
const crypto = require("crypto");
const { execFileSync } = require("child_process");

const pkg = require("./package.json");
const REPO = "amirreza.nazarizadeh/curs3d";

const TARGETS = {
  "linux-x64": "x86_64-unknown-linux-gnu",
  "linux-arm64": "aarch64-unknown-linux-gnu",
};

function fail(msg) {
  console.error(`curs3d: ${msg}`);
  process.exit(1);
}

function get(url, redirects = 5) {
  return new Promise((resolve, reject) => {
    (url.startsWith("http:") ? http : https)
      .get(url, { headers: { "User-Agent": "curs3d-npm-installer" } }, (res) => {
        if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
          if (redirects === 0) return reject(new Error("too many redirects"));
          res.resume();
          return resolve(get(new URL(res.headers.location, url).toString(), redirects - 1));
        }
        if (res.statusCode !== 200) {
          res.resume();
          return reject(new Error(`GET ${url} -> HTTP ${res.statusCode}`));
        }
        const chunks = [];
        res.on("data", (c) => chunks.push(c));
        res.on("end", () => resolve(Buffer.concat(chunks)));
      })
      .on("error", reject);
  });
}

async function main() {
  const key = `${process.platform}-${process.arch}`;
  const target = TARGETS[key];
  if (!target) {
    fail(`unsupported platform ${key}. curs3d is Linux-only (x64, arm64).`);
  }

  // CURS3D_DOWNLOAD_BASE lets mirrors and tests point somewhere else.
  const base =
    process.env.CURS3D_DOWNLOAD_BASE || `https://github.com/${REPO}/releases/download/v${pkg.version}`;
  const archive = `curs3d-${target}.tar.gz`;

  let tarball, sums;
  try {
    [tarball, sums] = await Promise.all([get(`${base}/${archive}`), get(`${base}/${archive}.sha256`)]);
  } catch (e) {
    fail(`download failed: ${e.message}`);
  }

  const expected = sums.toString("utf8").trim().split(/\s+/)[0].toLowerCase();
  const actual = crypto.createHash("sha256").update(tarball).digest("hex");
  if (expected !== actual) {
    fail(`checksum mismatch for ${archive} (expected ${expected}, got ${actual})`);
  }

  const binDir = path.join(__dirname, "bin");
  const tmp = path.join(binDir, archive);
  fs.mkdirSync(binDir, { recursive: true });
  fs.writeFileSync(tmp, tarball);
  try {
    execFileSync("tar", ["-xzf", tmp, "-C", binDir, "--strip-components=1", "--wildcards", "*/curs3d"], {
      stdio: "inherit",
    });
  } catch (e) {
    fail(`could not unpack ${archive}: ${e.message}`);
  } finally {
    fs.rmSync(tmp, { force: true });
  }
  fs.chmodSync(path.join(binDir, "curs3d"), 0o755);
}

main();
