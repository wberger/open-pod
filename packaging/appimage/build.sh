#!/usr/bin/env bash
# Builds target/appimage/open-pod-x86_64.AppImage: open-pod with its own FFmpeg (LGPL, shared,
# only the films' and music's codecs) in usr/lib, so the host needs no FFmpeg.
#
#  AppDir/
#    AppRun                 runs usr/bin/open-pod
#    open-pod.desktop, open-pod.png
#    usr/bin/open-pod       rpath $ORIGIN/../lib
#    usr/lib/libav*.so.*    replaceable (LGPL)
#    usr/share/licenses/ffmpeg/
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

# shellcheck source=../ffmpeg.sh
. "$HERE/../ffmpeg.sh"

# 1. FFmpeg, built once.
build_ffmpeg "$OUT"

# 2. The game against it. DT_RPATH (not RUNPATH) so libavformat finds libavcodec there too.
# Its own target dir: other RUSTFLAGS would rebuild the everyday one.
FFMPEG_DIR=$FFMPEG \
CARGO_TARGET_DIR=$OUT/cargo \
RUSTFLAGS='-C link-arg=-Wl,-rpath,$ORIGIN/../lib -C link-arg=-Wl,--disable-new-dtags' \
    cargo build --release -p open-pod --manifest-path "$WORKSPACE/Cargo.toml"

# 3. The AppDir.
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib"
cp "$OUT/cargo/release/open-pod" "$APPDIR/usr/bin/"
strip "$APPDIR/usr/bin/open-pod"
cp -a "$FFMPEG"/lib/lib*.so.* "$APPDIR/usr/lib/"
cp "$HERE/AppRun" "$HERE/open-pod.desktop" "$HERE/open-pod.png" "$APPDIR/"
chmod +x "$APPDIR/AppRun"

ffmpeg_license "$OUT" "$APPDIR/usr/share/licenses/ffmpeg"

# 4. The image, and FFmpeg's source beside it.
if [ ! -x "$TOOL" ]; then
    curl -fL -o "$TOOL" "$TOOL_URL"
    chmod +x "$TOOL"
fi
ARCH=x86_64 "$TOOL" --appimage-extract-and-run "$APPDIR" "$IMAGE"
echo "built $IMAGE (ship $OUT/ffmpeg-$FFMPEG_VERSION.tar.xz with it)"
