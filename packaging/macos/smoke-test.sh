#!/bin/bash
# Run the app in a disk image before it's published: that it starts on
# each kind of Mac it's built for, plans a stitch, and draws its window.
#
#   packaging/macos/smoke-test.sh dist/ZigZag-0.1.15.dmg
#
# publish-release.sh runs this before it tags anything. The app runs from
# the image with a scratch home folder: your settings, your open documents
# and a ZigZag that's already running are left alone.
set -euo pipefail
dmg=${1:-}
[[ -f "$dmg" ]] || { echo "Usage: $0 <ZigZag-x.y.z.dmg>" >&2; exit 1; }
[[ $(uname) == Darwin ]] || { echo "Run this on a Mac." >&2; exit 1; }

work=$(mktemp -d "${TMPDIR:-/tmp}/zigzag-smoke.XXXXXX")
mount="$work/image"
cleanup() {
    hdiutil detach -force -quiet "$mount" 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT
mkdir -p "$mount"
hdiutil attach -nobrowse -readonly -noautoopen -quiet -mountpoint "$mount" "$dmg"
app="$mount/ZigZag.app"
exe="$app/Contents/MacOS/zigzag-studio"
[[ -x "$exe" ]] || { echo "No ZigZag.app in $dmg" >&2; exit 1; }

svg="$(cd "$(dirname "$0")/../.." && pwd)/examples/badge.svg"
ran=0
for arch in $(lipo -archs "$exe"); do
    if [[ $arch == x86_64 && $(uname -m) == arm64 ]] && ! arch -x86_64 /usr/bin/true 2>/dev/null; then
        echo "Not run for Intel: Rosetta isn't installed (softwareupdate --install-rosetta)." >&2
        continue
    fi
    # 1. It starts and plans a stitch (what the updater asks of a copy
    # before installing it).
    said=$(arch "-$arch" "$exe" --self-check) || { echo "The $arch app failed its self-check." >&2; exit 1; }
    [[ "$said" == "zigzag-self-check ok"* ]] || { echo "The $arch app's self-check said: $said" >&2; exit 1; }
    echo "Self-check ($arch): $said"

    # 2. It opens a document and draws its window: a picture of it, taken
    # by the app itself two seconds in, after which it quits. (A home
    # folder and pictures of its own for each.)
    home="$work/home-$arch"
    shots="$work/shots-$arch"
    log="$work/launch-$arch.log"
    mkdir -p "$home" "$shots"
    HOME="$home" ZIGZAG_CAPTURE="$shots" ZIGZAG_CAPTURE_STILL=2 \
        arch "-$arch" "$exe" "$svg" --no-mcp > "$log" 2>&1 &
    pid=$!
    for _ in $(seq 1 120); do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.5
    done
    if kill -0 "$pid" 2>/dev/null; then
        kill "$pid" 2>/dev/null || true
        cat "$log" >&2
        echo "The $arch app didn't take its picture and quit within a minute." >&2
        exit 1
    fi
    wait "$pid" || { cat "$log" >&2; echo "The $arch app quit with an error." >&2; exit 1; }
    [[ -s "$shots/still-001.png" ]] || { cat "$log" >&2; echo "The $arch app drew no window." >&2; exit 1; }
    if ls "$home/Library/Application Support/ZigZag/crashes/"*.txt >/dev/null 2>&1; then
        cat "$home/Library/Application Support/ZigZag/crashes/"*.txt >&2
        echo "The $arch app logged a crash." >&2
        exit 1
    fi
    echo "Window ($arch): drawn."
    ran=$((ran + 1))
done
[[ $ran -gt 0 ]] || { echo "The app wasn't run on any architecture." >&2; exit 1; }
echo "Smoke test passed: $(basename "$dmg") starts, plans a stitch and draws its window ($ran of $(lipo -archs "$exe" | wc -w | tr -d ' ') architectures)."
