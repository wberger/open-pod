#!/usr/bin/env bash
# Builds target/macos/open-pod-macos-arm64.zip on an Apple Silicon Mac: open-pod.app with its own
# FFmpeg (LGPL, shared) in Contents/Frameworks. Unsigned: signed ad hoc, as arm64 requires.
#
#  open-pod.app/Contents/
#    Info.plist
#    MacOS/open-pod             rpath @executable_path/../Frameworks
#    Frameworks/libav*.dylib    named @rpath/…, replaceable (LGPL)
#    Resources/open-pod.icns
#    Resources/licenses/ffmpeg/
#
# Needs: Xcode's command line tools, cargo, make, curl. Downloads FFmpeg's source once.
# OPEN_POD_PACKAGE_OUT replaces target/macos.
set -euo pipefail

# Every compiler, FFmpeg's and the crates' C, builds for this macOS and newer.
export MACOSX_DEPLOYMENT_TARGET=11.0

HERE=$(cd "$(dirname "$0")" && pwd)
WORKSPACE=$(cd "$HERE/../.." && pwd)
OUT=${OPEN_POD_PACKAGE_OUT:-$WORKSPACE/target/macos}
FFMPEG=$OUT/ffmpeg
APP=$OUT/open-pod.app
CONTENTS=$APP/Contents
ZIP=$OUT/open-pod-macos-arm64.zip
VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$WORKSPACE/Cargo.toml")

# shellcheck source=../ffmpeg.sh
. "$HERE/../ffmpeg.sh"

# 1. FFmpeg, built once, its libraries named @rpath/… so the bundle's are found.
build_ffmpeg "$OUT" --install-name-dir=@rpath

# 2. The game against it, looking in the bundle's Frameworks.
FFMPEG_DIR=$FFMPEG \
CARGO_TARGET_DIR=$OUT/cargo \
RUSTFLAGS='-C link-arg=-Wl,-rpath,@executable_path/../Frameworks' \
    cargo build --release -p open-pod --manifest-path "$WORKSPACE/Cargo.toml"

# 3. The bundle.
rm -rf "$APP"
mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Frameworks" "$CONTENTS/Resources"
cp "$OUT/cargo/release/open-pod" "$CONTENTS/MacOS/"
strip -x "$CONTENTS/MacOS/open-pod"
sed -e "s/@VERSION@/$VERSION/" -e "s/@MINIMUM@/$MACOSX_DEPLOYMENT_TARGET/" \
    "$HERE/Info.plist" > "$CONTENTS/Info.plist"

# Each library under the name it is loaded by (libavcodec.62.dylib), the file behind the links.
for lib in "$FFMPEG"/lib/lib*.dylib; do
    name=$(otool -D "$lib" | tail -n 1)
    cp -L "$lib" "$CONTENTS/Frameworks/${name##*/}"
done

# The icon set's slots up to the source's 256 px: name, pixels.
ICONSET=$OUT/open-pod.iconset
rm -rf "$ICONSET"
mkdir -p "$ICONSET"
while read -r name pixels; do
    sips -z "$pixels" "$pixels" "$WORKSPACE/packaging/appimage/open-pod.png" \
        --out "$ICONSET/icon_$name.png" >/dev/null
done <<EOF
16x16 16
16x16@2x 32
32x32 32
32x32@2x 64
128x128 128
128x128@2x 256
256x256 256
EOF
iconutil -c icns "$ICONSET" -o "$CONTENTS/Resources/open-pod.icns"

ffmpeg_license "$OUT" "$CONTENTS/Resources/licenses/ffmpeg"

# Every library loaded must be the system's or shipped: a Homebrew one would be missing on the
# player's Mac.
for file in "$CONTENTS/MacOS/open-pod" "$CONTENTS"/Frameworks/*.dylib; do
    otool -L "$file" | tail -n +2 | awk '{print $1}'
done | sort -u | while read -r lib; do
    case $lib in
        /usr/lib/* | /System/*) ;;
        @rpath/*) [ -f "$CONTENTS/Frameworks/${lib#@rpath/}" ] || { echo "not shipped: $lib" >&2; exit 1; } ;;
        *) echo "not shipped: $lib" >&2; exit 1 ;;
    esac
done

# Ad hoc: arm64 runs no unsigned code. The libraries first, then the app sealing them.
codesign --force --sign - "$CONTENTS"/Frameworks/*.dylib
codesign --force --sign - "$APP"
codesign --verify --strict "$APP"

# 4. The zip, and FFmpeg's source beside it.
rm -f "$ZIP"
ditto -c -k --keepParent "$APP" "$ZIP"
echo "built $ZIP (ship $OUT/ffmpeg-$FFMPEG_VERSION.tar.xz with it)"
