#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
applications="$HOME/Applications"
app="$applications/Ardia.app"
staging="$applications/.Ardia.app.new"
previous="$applications/.Ardia.app.previous"
build_output="$root/target/ardia-daily"
installed=0

cleanup() {
  local status=$?
  trap - EXIT INT TERM HUP
  rm -rf "$staging"
  if [ -e "$previous" ]; then
    if [ ! -e "$app" ]; then
      mv "$previous" "$app" || status=1
    else
      rm -rf "$previous"
    fi
  fi
  if [ "$installed" -eq 1 ]; then
    rm -rf "$build_output"
  fi
  exit "$status"
}

trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

mkdir -p "$applications"
if [ -e "$previous" ] && [ ! -e "$app" ]; then
  mv "$previous" "$app"
else
  rm -rf "$previous"
fi
rm -rf "$staging"

cd "$root"
scripts/build-gpui-macos.sh --release --brand release --out target/ardia-daily
ditto target/ardia-daily/Ardia.app "$staging"

if [ -e "$app" ]; then
  mv "$app" "$previous"
fi

if mv "$staging" "$app"; then
  installed=1
else
  if [ -e "$previous" ]; then
    mv "$previous" "$app"
  fi
  exit 1
fi

printf 'Installed %s\n' "$app"
