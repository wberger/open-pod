# Sourced by the package builds: FFmpeg built once, LGPL, only the films' and music's codecs.
#   build_ffmpeg OUT [configure args...]   → OUT/ffmpeg (lib, include, bin), OUT/ffmpeg-$FFMPEG_VERSION.tar.xz
#     shared; with "${FFMPEG_STATIC[@]}" static. Sets FFMPEG_REBUILT=1 when it built.
#   ffmpeg_license OUT DEST [HOW LINKED]   → DEST/COPYING.LGPLv2.1, DEST/README
#   ffmpeg_linked PROGRAM                  fails unless every enabled component is linked in

FFMPEG_VERSION=9.1
FFMPEG_URL=https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz

# The films: Indeo 4 with MS ADPCM or PCM in AVI; the music: MP3, WAV or FLAC; a disc image's
# music encoded to FLAC.
# Nothing autodetected (no GPL, no system libraries); no x86 asm (needs nasm, not speed).
FFMPEG_CONFIGURE=(
    --enable-shared --disable-static
    --disable-programs --disable-doc --disable-network --disable-x86asm
    --disable-autodetect --disable-everything
    --disable-avdevice --disable-avfilter
    --enable-protocol=file
    --enable-demuxer=avi,mp3,wav,flac
    --enable-parser=mpegaudio,flac
    --enable-decoder=indeo4,adpcm_ms,adpcm_ima_wav,pcm_s16le,pcm_u8,mp3,mp3float,flac
    --enable-encoder=flac
    --enable-muxer=flac
)

# For linking into the program, which is position independent. Overrides the above.
FFMPEG_STATIC=(--disable-shared --enable-static --enable-pic)

FFMPEG_REBUILT=0

build_ffmpeg() {
    local out=$1
    shift
    FFMPEG_CONFIGURE+=("$@")

    local tarball=$out/ffmpeg-$FFMPEG_VERSION.tar.xz
    mkdir -p "$out"
    [ -f "$tarball" ] || curl -fL -o "$tarball" "$FFMPEG_URL"
    # Built before with the same flags: kept. Other flags: built again.
    local stamp=$out/ffmpeg/configure.txt
    [ "$(cat "$stamp" 2>/dev/null)" = "${FFMPEG_CONFIGURE[*]}" ] && return

    rm -rf "$out/ffmpeg" "$out/ffmpeg-$FFMPEG_VERSION"
    tar -xf "$tarball" -C "$out"
    (
        cd "$out/ffmpeg-$FFMPEG_VERSION"
        ./configure --prefix="$out/ffmpeg" "${FFMPEG_CONFIGURE[@]}"
        make -j"$(getconf _NPROCESSORS_ONLN)"   # nproc: not on macOS
        make install
    )
    echo "${FFMPEG_CONFIGURE[*]}" > "$stamp"
    FFMPEG_REBUILT=1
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

# A static FFmpeg goes into ffmpeg-sys-next's rlib when that crate is compiled, so a stale one
# can survive an FFmpeg rebuild: check the program for each enabled component's symbol
# (`--enable-decoder=flac` → `ff_flac_decoder`).
ffmpeg_linked() {
    local program=$1 symbols missing=()
    symbols=$(nm "$program")
    for flag in "${FFMPEG_CONFIGURE[@]}"; do
        [[ $flag =~ ^--enable-(decoder|encoder|muxer|demuxer|parser)=(.+)$ ]] || continue
        local kind=${BASH_REMATCH[1]}
        for name in ${BASH_REMATCH[2]//,/ }; do
            grep -qw "ff_${name}_${kind}" <<<"$symbols" || missing+=("${name} ${kind}")
        done
    done
    if [ ${#missing[@]} -gt 0 ]; then
        echo "FFmpeg components missing from $program: ${missing[*]}" >&2
        return 1
    fi
}
