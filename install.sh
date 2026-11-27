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

if [ "$TAG" = latest ]; then
  url="https://github.com/$REPO/releases/latest/download/boat-estimate-$target.tar.gz"
else
  url="https://github.com/$REPO/releases/download/$TAG/boat-estimate-$target.tar.gz"
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM
curl -fsSL "$url" | tar -xz -C "$tmp"
"$tmp/boat-estimate" "$@" < /dev/null
