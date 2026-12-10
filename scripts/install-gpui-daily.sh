#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
applications="$HOME/Applications"
app="$applications/Ardia.app"
staging="$applications/.Ardia.app.new"
previous="$applications/.Ardia.app.previous"

cd "$root"
scripts/build-gpui-macos.sh --release --brand release --out target/ardia-daily
mkdir -p "$applications"
rm -rf "$staging" "$previous"
ditto target/ardia-daily/Ardia.app "$staging"

if [ -e "$app" ]; then
  mv "$app" "$previous"
fi

if mv "$staging" "$app"; then
  rm -rf "$previous"
else
  if [ -e "$previous" ]; then
    mv "$previous" "$app"
  fi
  exit 1
fi

printf 'Installed %s\n' "$app"
