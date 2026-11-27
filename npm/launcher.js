#!/usr/bin/env node
// Runs the prebuilt binary from the platform package npm installed (see npm/build.mjs).
"use strict";
const { spawnSync } = require("node:child_process");

const platform = `${process.platform}-${process.arch}`;
const pkg = require("./platforms.json")[platform];
const exe = process.platform === "win32" ? "boat-estimate.exe" : "boat-estimate";

let bin;
try {
  bin = require.resolve(`${pkg}/bin/${exe}`);
} catch {
  console.error(
    `boat-estimate: no prebuilt binary for ${platform}${pkg ? ` (${pkg} not installed)` : ""}.\n` +
      "Builds exist for linux/macOS/windows on x64 and arm64. Try `npm i -g boat-estimate`, or build from\n" +
      "source: cargo install --git https://github.com/Hexay/boat-estimate"
  );
  process.exit(1);
}

const r = spawnSync(bin, process.argv.slice(2), { stdio: "inherit" });
if (r.error) {
  console.error(`boat-estimate: ${r.error.message}`);
  process.exit(1);
}
if (r.signal) process.kill(process.pid, r.signal);
process.exit(r.status ?? 1);
