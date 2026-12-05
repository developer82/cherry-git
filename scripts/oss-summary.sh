#!/usr/bin/env bash
# Checks docs/oss.md against Cargo.lock and summarizes third-party licenses.
#
#   scripts/oss-summary.sh
#
# Prints:
#   1. Direct (non-workspace) crate dependencies with their locked version and
#      license, marking any that docs/oss.md does not list.
#   2. A count of every third-party crate in Cargo.lock per license
#      expression, for the "Transitive dependencies" section of docs/oss.md.
#   3. Crates whose license is copyleft, custom (LicenseRef), or missing, so
#      they can be reviewed.
#
#   4. Whether the About dialog's license list
#      (crates/infrastructure/licenses/third_party.json) matches Cargo.lock.
#
# Exits with status 1 when a direct dependency is missing from docs/oss.md
# or the license list is out of date (regenerate it with
# scripts/generate-licenses.py). Needs `cargo`, `jq`, and Python 3; reads
# only local metadata (`--offline`).
set -euo pipefail

cd "$(dirname "$0")/.."

if ! command -v jq >/dev/null 2>&1; then
    echo "error: jq is required (macOS: brew install jq; Linux: your package manager)" >&2
    exit 2
fi

metadata="$(cargo metadata --format-version 1 --locked --offline)"
oss_doc="docs/oss.md"
if [[ ! -f "$oss_doc" ]]; then
    echo "error: $oss_doc not found" >&2
    exit 2
fi

# Direct dependencies: declared by a workspace member, not a path dependency.
# The locked version is the one whose package id the member's resolve node
# points to, so crates present in several versions report the right one.
direct="$(jq -r '
    . as $m
    | [$m.workspace_members[]] as $ws
    | [$m.resolve.nodes[] | select(.id as $i | $ws | index($i)) | .deps[].pkg] | unique as $ids
    | $m.packages[]
    | select(.id as $i | $ids | index($i))
    | select(.source != null)
    | "\(.name)\t\(.version)\t\(.license // "UNKNOWN")"
' <<<"$metadata" | sort -u)"

printf '==> Direct crate dependencies (name, locked version, license)\n'
missing=0
while IFS=$'\t' read -r name version license; do
    if grep -Eq "^\| *\`$name\` *\|" "$oss_doc"; then
        mark="  "
    else
        mark="!!"
        missing=1
    fi
    printf '%s %-26s %-22s %s\n' "$mark" "$name" "$version" "$license"
done <<<"$direct"

printf '\n==> All third-party crates in Cargo.lock by license\n'
jq -r '.packages[] | select(.source != null) | (.license // "UNKNOWN")' <<<"$metadata" \
    | sort | uniq -c | sort -rn
total="$(jq '[.packages[] | select(.source != null)] | length' <<<"$metadata")"
printf 'Total third-party crates: %s\n' "$total"

printf '\n==> Licenses to review (copyleft, custom, or missing)\n'
jq -r '
    .packages[]
    | select(.source != null)
    | select((.license // "UNKNOWN") | test("GPL|MPL|EPL|CDDL|SSPL|OSL|EUPL|LicenseRef|UNKNOWN"))
    | "\(.name) \(.version)\t\(.license // "UNKNOWN")"
' <<<"$metadata" | sort -u

printf '\n==> About dialog license list\n'
stale=0
if ! python3 scripts/generate-licenses.py --check; then
    stale=1
fi

if [[ $missing -ne 0 ]]; then
    printf '\nerror: direct dependencies marked !! are not listed in %s\n' "$oss_doc" >&2
fi
if [[ $missing -ne 0 || $stale -ne 0 ]]; then
    exit 1
fi
