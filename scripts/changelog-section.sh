#!/usr/bin/env bash
# Print the CHANGELOG.md section of one version (without its "## <version> …" heading).
# usage: scripts/changelog-section.sh 1.2.0
set -euo pipefail
cd "$(dirname "$0")/.."
V=${1:?version}
awk -v v="$V" '
  /^## / { if (found) exit; if ($2 == v) { found = 1; next } }
  found { print }
' CHANGELOG.md | sed -e '/./,$!d' | sed -e ':a' -e '/^\n*$/{$d;N;ba' -e '}'
