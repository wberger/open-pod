#!/usr/bin/env bash
# Cross-builds target/windows/open-pod-windows-x86_64.zip on Linux with MinGW-w64: open-pod.exe with
# its own FFmpeg (LGPL, shared) as DLLs beside it.
#
#  open-pod/
#    open-pod.exe
#    av*.dll, sw*.dll       replaceable (LGPL)
#    licenses/ffmpeg/
#
# Needs: rustup's x86_64-pc-windows-gnu target, x86_64-w64-mingw32-gcc (win32 threads), make, curl,
# zip. Downloads FFmpeg's source once. OPEN_POD_PACKAGE_OUT replaces target/windows.
set -euo pipefail

TARGET=x86_64-pc-windows-gnu
CROSS=x86_64-w64-mingw32-

HERE=$(cd "$(dirname "$0")" && pwd)
WORKSPACE=$(cd "$HERE/../.." && pwd)
OUT=${OPEN_POD_PACKAGE_OUT:-$WORKSPACE/target/windows}
FFMPEG=$OUT/ffmpeg
DIST=$OUT/open-pod
ZIP=$OUT/open-pod-windows-x86_64.zip

# shellcheck source=../ffmpeg.sh
. "$HERE/../ffmpeg.sh"

# 1. FFmpeg, built once. Windows threads and a static libgcc: no MinGW DLLs to ship.
build_ffmpeg "$OUT" \
    --target-os=mingw32 --arch=x86_64 --cross-prefix=$CROSS \
    --enable-w32threads --disable-pthreads \
    --extra-ldflags=-static-libgcc

# Installed though not built (no D3D). ffmpeg-sys-next binds them when MinGW has <d3d11.h>,
# <d3d12.h>, which fails: D3D12's needs <d3d12video.h>, not in MinGW; D3D11's pulls in <windows.h>,
# whose packing breaks the bindings of clang's AMX intrinsics (__tile1024i).
rm -f "$FFMPEG"/include/libavutil/hwcontext_d3d1*.h

# 2. The game against it.
FFMPEG_DIR=$FFMPEG \
CARGO_TARGET_DIR=$OUT/cargo \
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=${CROSS}gcc \
    cargo build --release -p open-pod --target $TARGET --manifest-path "$WORKSPACE/Cargo.toml"

# 3. The folder.
rm -rf "$DIST"
mkdir -p "$DIST"
cp "$OUT/cargo/$TARGET/release/open-pod.exe" "$DIST/"
${CROSS}strip "$DIST/open-pod.exe"
cp "$FFMPEG"/bin/*.dll "$DIST/"
ffmpeg_license "$OUT" "$DIST/licenses/ffmpeg"

# Every DLL needed must be Windows' own or shipped: a MinGW one would be missing on the player's PC.
for file in "$DIST"/*.exe "$DIST"/*.dll; do
    ${CROSS}objdump -p "$file" | sed -n 's/^\s*DLL Name: //p'
done | sort -u | while read -r dll; do
    [ -f "$DIST/$dll" ] && continue
    case ${dll,,} in
        lib*.dll) echo "not shipped: $dll" >&2; exit 1 ;;
    esac
done

# The exports asking hybrid-graphics laptops for the dedicated GPU (`apps/game/build.rs`).
EXPORTED=$(${CROSS}objdump -p "$DIST/open-pod.exe")
for name in NvOptimusEnablement AmdPowerXpressRequestHighPerformance; do
    grep -qw "$name" <<<"$EXPORTED" || { echo "not exported: $name" >&2; exit 1; }
done

# 4. The zip, and FFmpeg's source beside it.
rm -f "$ZIP"
(cd "$OUT" && zip -qr "$ZIP" open-pod)
echo "built $ZIP (ship $OUT/ffmpeg-$FFMPEG_VERSION.tar.xz with it)"
