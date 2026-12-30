#!/usr/bin/env bash
# Builds target/appimage/open-pod-x86_64.AppImage: open-pod with its own FFmpeg (LGPL, only
# the films' and music's codecs) linked in, so the host needs no FFmpeg. Not as shared libraries:
# virus scanners took the small libavformat.so for a trojan. Beside it,
# open-pod-linux-x86_64.tar.gz: the same program without AppImage's runtime, also flagged.
#
#  AppDir/
#    AppRun                 runs usr/bin/open-pod
#    io.github.wberger.open-pod.desktop   → usr/share/applications/
#    open-pod.png
#    usr/bin/open-pod
#    usr/share/applications/io.github.wberger.open-pod.desktop   where AppStream looks for it
#    usr/share/metainfo/io.github.wberger.open-pod.appdata.xml   AppStream: catalog, software centres
#    usr/share/licenses/ffmpeg/
#  open-pod/                the archive's folder
#    open-pod
#    licenses/ffmpeg/
#
# The image carries its update information (zsync, from the latest GitHub release of
# $GITHUB_REPOSITORY, else wberger/open-pod); appimagetool writes the .zsync file beside it,
# which the release publishes with it.
#
# Needs: cargo, a C compiler, make, curl. Downloads FFmpeg's source and appimagetool once.
# OPEN_POD_PACKAGE_OUT replaces target/appimage (the container uses its own).
set -euo pipefail

TOOL_URL=https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage

HERE=$(cd "$(dirname "$0")" && pwd)
WORKSPACE=$(cd "$HERE/../.." && pwd)
OUT=${OPEN_POD_PACKAGE_OUT:-$WORKSPACE/target/appimage}
FFMPEG=$OUT/ffmpeg
APPDIR=$OUT/AppDir
TOOL=$OUT/appimagetool
IMAGE=$OUT/open-pod-x86_64.AppImage
APP_ID=io.github.wberger.open-pod
REPOSITORY=${GITHUB_REPOSITORY:-wberger/open-pod}
UPDATE_INFO="gh-releases-zsync|${REPOSITORY%%/*}|${REPOSITORY#*/}|latest|$(basename "$IMAGE").zsync"
DIST=$OUT/open-pod
ARCHIVE=$OUT/open-pod-linux-x86_64.tar.gz

# shellcheck source=../ffmpeg.sh
. "$HERE/../ffmpeg.sh"

# 1. FFmpeg, built once.
build_ffmpeg "$OUT" "${FFMPEG_STATIC[@]}"

# 2. The game with it. Its own target dir: another FFMPEG_DIR would rebuild the everyday one.
#    A new FFmpeg: ffmpeg-sys-next compiled again, since its rlib holds the old one.
if [ "$FFMPEG_REBUILT" = 1 ]; then
    cargo clean --release -p ffmpeg-sys-next --target-dir "$OUT/cargo" \
        --manifest-path "$WORKSPACE/Cargo.toml"
fi
FFMPEG_DIR=$FFMPEG \
CARGO_TARGET_DIR=$OUT/cargo \
    cargo build --release -p open-pod --features static-ffmpeg --manifest-path "$WORKSPACE/Cargo.toml"
ffmpeg_linked "$OUT/cargo/release/open-pod"

# 3. The AppDir.
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications"
cp "$OUT/cargo/release/open-pod" "$APPDIR/usr/bin/"
strip "$APPDIR/usr/bin/open-pod"
cp "$HERE/AppRun" "$HERE/open-pod.png" "$APPDIR/"
cp "$HERE/$APP_ID.desktop" "$APPDIR/usr/share/applications/"
ln -s "usr/share/applications/$APP_ID.desktop" "$APPDIR/$APP_ID.desktop"
chmod +x "$APPDIR/AppRun"

# The metainfo's release: the workspace version, built today.
VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$WORKSPACE/Cargo.toml")
mkdir -p "$APPDIR/usr/share/metainfo"
sed -e "s/@VERSION@/$VERSION/" -e "s/@DATE@/$(date -u +%Y-%m-%d)/" \
    "$HERE/$APP_ID.appdata.xml" > "$APPDIR/usr/share/metainfo/$APP_ID.appdata.xml"

ffmpeg_license "$OUT" "$APPDIR/usr/share/licenses/ffmpeg" "linked into it"

# 4. The image, and FFmpeg's source beside it.
if [ ! -x "$TOOL" ]; then
    curl -fL -o "$TOOL" "$TOOL_URL"
    chmod +x "$TOOL"
fi
# From the output folder: zsyncmake writes there, and the container's working folder is not
# writable.
(cd "$OUT" && ARCH=x86_64 "$TOOL" --appimage-extract-and-run -u "$UPDATE_INFO" "$APPDIR" "$IMAGE")

# 5. The archive.
rm -rf "$DIST"
mkdir -p "$DIST/licenses"
cp "$APPDIR/usr/bin/open-pod" "$DIST/"
cp -r "$APPDIR/usr/share/licenses/ffmpeg" "$DIST/licenses/"
tar -czf "$ARCHIVE" --owner=0 --group=0 -C "$OUT" open-pod
echo "built $IMAGE, $ARCHIVE (ship $OUT/ffmpeg-$FFMPEG_VERSION.tar.xz with it)"
