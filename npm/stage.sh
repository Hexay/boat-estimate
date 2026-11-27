#!/bin/sh
# Unpack release archives and build the npm packages: npm/stage.sh <archives-dir> <version> <out-dir>
set -eu
archives="$1" version="$2" out="$3"
bins="$(mktemp -d)"
trap 'rm -rf "$bins"' EXIT

for f in "$archives"/boat-estimate-*.tar.gz "$archives"/boat-estimate-*.zip; do
  [ -e "$f" ] || continue
  target="$(basename "$f")"
  target="${target#boat-estimate-}"
  target="${target%.tar.gz}"
  target="${target%.zip}"
  mkdir -p "$bins/$target"
  case "$f" in
    *.zip) unzip -q "$f" -d "$bins/$target" ;;
    *) tar -xzf "$f" -C "$bins/$target" ;;
  esac
done

node "$(dirname "$0")/build.mjs" "$bins" "$version" "$out"
