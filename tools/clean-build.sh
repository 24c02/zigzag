#!/bin/bash
# Clear old object files out of the build folder.
#
#   tools/clean-build.sh [--days N] [--dry-run] [CHECKOUT ...]
#
# rustc leaves the object files of this project's own crates in
# target/*/deps (some 256 a build, more with each edit), and cargo never
# removes them: after weeks of work there are hundreds of thousands. On
# macOS that makes every newly built program slow to start, tests too:
# the system lists the whole folder the first time each one runs (seconds
# at 100,000 files, half a minute at 600,000).
#
# This removes the object files not written for N days (2, unless given)
# from the target folder of each checkout named (this one, unless given).
# Nothing else is touched: the programs built, the libraries, and whatever
# else is kept under target/ stay. What's removed is rebuilt when needed.
set -euo pipefail

days=2
dry=
checkouts=()
while [ $# -gt 0 ]; do
    case "$1" in
        --days) days=${2:?--days needs a number}; shift 2 ;;
        --dry-run) dry=1; shift ;;
        -h|--help) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        --) shift; checkouts+=("$@"); break ;;
        -*) echo "unknown option: $1" >&2; exit 2 ;;
        *) checkouts+=("$1"); shift ;;
    esac
done
case "$days" in ''|*[!0-9]*) echo "--days needs a whole number, not '$days'" >&2; exit 2 ;; esac
[ ${#checkouts[@]} -gt 0 ] || checkouts=("$(cd "$(dirname "$0")/.." && pwd)")

for checkout in "${checkouts[@]}"; do
    target=$checkout/target
    case "$target" in /*|./*) ;; *) target="./$target" ;; esac
    # (Only a cargo build folder: it marks its own with CACHEDIR.TAG.)
    [ -f "$target/CACHEDIR.TAG" ] || continue
    old=(-path '*/deps/*' -name '*.o' -type f -mtime "+$days")
    if [ -n "$dry" ]; then
        count=$(find "$target" "${old[@]}" | wc -l | tr -d ' ')
        echo "$target: $count object files older than $days days (not removed)"
    else
        count=$(find "$target" "${old[@]}" -delete -print | wc -l | tr -d ' ')
        echo "$target: removed $count object files older than $days days"
    fi
done
