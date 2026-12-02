#!/bin/bash
# Try the updater's install, start to finish, without a real release:
# makes a pretend "installed" ZigZag and a pretend release 99.0.0 (a disk
# image and checksums, as publish-release.sh makes them) in a scratch
# folder, and has the updater install the one over the other.
#
#   packaging/macos/test-update.sh
#
# Nothing outside the scratch folder is touched: not /Applications, not
# your settings. Needs dist/ZigZag.app (it builds one if there isn't).
set -euo pipefail
cd "$(dirname "$0")/../.."
[[ $(uname) == Darwin ]] || { echo "Run this on a Mac." >&2; exit 1; }

# (An app from before the updater asked a copy whether it runs would open
# a window when asked: build one that answers.)
if ! grep -q "zigzag-self-check ok" dist/ZigZag.app/Contents/MacOS/zigzag-studio 2>/dev/null; then
    bash packaging/macos/make-app.sh
fi
work=$(mktemp -d "${TMPDIR:-/tmp}/zigzag-update-test.XXXXXX")
server_pid=
trap '[ -n "$server_pid" ] && kill "$server_pid" 2>/dev/null || true; rm -rf "$work"' EXIT
new=99.0.0

# The copy that's "installed". (Signed by nobody, like the pretend release:
# a copy signed with a Developer ID takes updates only from that team,
# which is the point, and would turn the pretend release down.)
mkdir -p "$work/Applications"
cp -R dist/ZigZag.app "$work/Applications/"
codesign --force --deep --sign - "$work/Applications/ZigZag.app" 2>/dev/null

# The release: the same app with a later version, in a disk image.
mkdir -p "$work/image" "$work/release"
cp -R dist/ZigZag.app "$work/image/"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $new" "$work/image/ZigZag.app/Contents/Info.plist"
codesign --force --deep --sign - "$work/image/ZigZag.app" 2>/dev/null
ln -s /Applications "$work/image/Applications"
dmg="$work/release/ZigZag-$new.dmg"
hdiutil create -volname "ZigZag $new" -srcfolder "$work/image" -ov -format UDZO "$dmg" >/dev/null
(cd "$work/release" && shasum -a 256 "ZigZag-$new.dmg" > SHA256SUMS.txt)
# (And one whose checksum is for something else.)
mkdir -p "$work/bad"
echo "$(printf 'x' | shasum -a 256 | cut -d' ' -f1)  ZigZag-$new.dmg" > "$work/bad/SHA256SUMS.txt"

port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$work" >/dev/null 2>&1 &
server_pid=$!
for _ in 1 2 3 4 5 6 7 8 9 10; do
    curl -fsS "http://127.0.0.1:$port/" >/dev/null 2>&1 && break
    sleep 0.1
done
base="http://127.0.0.1:$port"

feed() { # feed <checksums path relative to $work> <out>
    cat > "$2" <<JSON
{ "tag_name": "v$new", "draft": false, "prerelease": false,
  "html_url": "https://github.com/simpsoka/zigzag/releases/tag/v$new",
  "body": "## Pretend\n\n- A release made by test-update.sh.",
  "assets": [
    { "name": "ZigZag-$new.dmg", "size": $(stat -f %z "$dmg"), "browser_download_url": "$base/release/ZigZag-$new.dmg" },
    { "name": "SHA256SUMS.txt", "size": 1, "browser_download_url": "$base/$1" }
  ] }
JSON
}
feed "release/SHA256SUMS.txt" "$work/latest.json"
feed "bad/SHA256SUMS.txt" "$work/latest-bad.json"

ZIGZAG_TEST_APP="$work/Applications/ZigZag.app" \
ZIGZAG_TEST_FEED="$base/latest.json" \
ZIGZAG_TEST_BAD_FEED="$base/latest-bad.json" \
    cargo test --features gui --bin zigzag-studio -- --ignored --exact update::tests::installs_a_release_made_here
echo "The updater installed $new over $(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1), and went back again."
