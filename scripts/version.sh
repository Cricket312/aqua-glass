#!/usr/bin/env bash
# Print the application version — the single source of truth is
# [workspace.package] version in Cargo.toml (all crates inherit it).
set -euo pipefail
cd "$(dirname "$0")/.."
awk '/^\[workspace\.package\]/{w=1;next} /^\[/{w=0} w && /^version *=/{gsub(/[" ]/,"",$0); sub(/^version=/,"",$0); print; exit}' Cargo.toml
