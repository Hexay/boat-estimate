#!/bin/sh
# Usage: curl -fsSL https://boat.dev/estimate.sh | sh            (flags: ... | sh -s -- --by-project)
set -eu

REPO="${BOAT_ESTIMATE_REPO:-Hexay/boat-estimate}"
TAG="${BOAT_ESTIMATE_TAG:-latest}"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) target=x86_64-unknown-linux-musl ;;
  Linux-aarch64 | Linux-arm64) target=aarch64-unknown-linux-musl ;;
  Darwin-x86_64) target=x86_64-apple-darwin ;;
  Darwin-arm64) target=aarch64-apple-darwin ;;
  MINGW* | MSYS* | CYGWIN*)
    echo "boat-estimate: on Windows run this in PowerShell instead: irm https://boat.dev/estimate.ps1 | iex" >&2
    exit 1 ;;
  *) echo "boat-estimate: no build for $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac

asset="boat-estimate-$target.tar.gz"
if [ "$TAG" = latest ]; then
  base="https://github.com/$REPO/releases/latest/download"
else
  base="https://github.com/$REPO/releases/download/$TAG"
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM
curl -fsSL "$base/$asset" -o "$tmp/$asset"
curl -fsSL "$base/SHA256SUMS" -o "$tmp/SHA256SUMS"

expected="$(awk -v a="$asset" '$2 == a || $2 == "*" a { print $1 }' "$tmp/SHA256SUMS")"
if [ -z "$expected" ] || [ "$(printf '%s\n' "$expected" | wc -l)" -ne 1 ]; then
  echo "boat-estimate: no single checksum for $asset in SHA256SUMS" >&2; exit 1
fi
if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum "$tmp/$asset" | awk '{print $1}')"
else
  actual="$(shasum -a 256 "$tmp/$asset" | awk '{print $1}')"
fi
if [ "$actual" != "$expected" ]; then
  echo "boat-estimate: checksum mismatch for $asset (expected $expected, got $actual)" >&2; exit 1
fi

tar -xzf "$tmp/$asset" -C "$tmp"
"$tmp/boat-estimate" "$@" < /dev/null
