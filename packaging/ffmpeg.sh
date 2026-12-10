# Sourced by the package builds: FFmpeg built once, LGPL, only the films' and music's codecs.
#   build_ffmpeg OUT [configure args...]   → OUT/ffmpeg (lib, include, bin), OUT/ffmpeg-$FFMPEG_VERSION.tar.xz
#     shared; with "${FFMPEG_STATIC[@]}" static
#   ffmpeg_license OUT DEST [HOW LINKED]   → DEST/COPYING.LGPLv2.1, DEST/README

FFMPEG_VERSION=9.1
FFMPEG_URL=https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz

# The films: Indeo 4 with MS ADPCM or PCM in AVI; the music: MP3 or WAV.
# Nothing autodetected (no GPL, no system libraries); no x86 asm (needs nasm, not speed).
FFMPEG_CONFIGURE=(
    --enable-shared --disable-static
    --disable-programs --disable-doc --disable-network --disable-x86asm
    --disable-autodetect --disable-everything
    --disable-avdevice --disable-avfilter
    --enable-protocol=file
    --enable-demuxer=avi,mp3,wav
    --enable-parser=mpegaudio
    --enable-decoder=indeo4,adpcm_ms,adpcm_ima_wav,pcm_s16le,pcm_u8,mp3,mp3float
)

# For linking into the program, which is position independent. Overrides the above.
FFMPEG_STATIC=(--disable-shared --enable-static --enable-pic)

build_ffmpeg() {
    local out=$1
    shift
    FFMPEG_CONFIGURE+=("$@")

    local tarball=$out/ffmpeg-$FFMPEG_VERSION.tar.xz
    mkdir -p "$out"
    [ -f "$tarball" ] || curl -fL -o "$tarball" "$FFMPEG_URL"
    [ -d "$out/ffmpeg/include/libavcodec" ] && return

    rm -rf "$out/ffmpeg-$FFMPEG_VERSION"
    tar -xf "$tarball" -C "$out"
    (
        cd "$out/ffmpeg-$FFMPEG_VERSION"
        ./configure --prefix="$out/ffmpeg" "${FFMPEG_CONFIGURE[@]}"
        make -j"$(getconf _NPROCESSORS_ONLN)"   # nproc: not on macOS
        make install
    )
}

ffmpeg_license() {
    local out=$1 dest=$2
    local linked=${3:-as shared libraries beside it, which may be replaced}
    mkdir -p "$dest"
    cp "$out/ffmpeg-$FFMPEG_VERSION/COPYING.LGPLv2.1" "$dest/"
    cat > "$dest/README" <<EOF
This program uses FFmpeg $FFMPEG_VERSION (https://ffmpeg.org) under the LGPL 2.1 or later,
$linked.
Source: $FFMPEG_URL (also distributed beside this package)
Configured: ${FFMPEG_CONFIGURE[*]}
EOF
}
