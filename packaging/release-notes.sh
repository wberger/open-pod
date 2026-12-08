#!/usr/bin/env bash
# Prints the release notes of a version: its section of CHANGELOG.md, without the heading.
# Fails when the version has none.
#
#   packaging/release-notes.sh 1.2.0
set -euo pipefail

version=${1:?usage: release-notes.sh <version>}
changelog="$(dirname "$0")/../CHANGELOG.md"

notes=$(awk -v heading="## $version" '
    $0 == heading { inside = 1; next }
    inside && /^## / { exit }
    inside { print }
' "$changelog")

if [[ -z "${notes//[[:space:]]/}" ]]; then
    echo "CHANGELOG.md has no notes for $version" >&2
    exit 1
fi
printf '%s\n' "$notes"
