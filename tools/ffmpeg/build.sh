#!/bin/sh
# Builds the FFmpeg that comes with the song engine: LGPL (no --enable-gpl, no --enable-nonfree), static, and only
# what the engine uses. That is every audio decoder and demuxer FFmpeg has of its own (to read a song), a few
# picture decoders (an embedded cover), raw float samples and one JPEG out, and files and pipes for input and output.
# No network, no encoders beyond those two, no outside libraries.
#
#   tools/ffmpeg/build.sh WORK_DIR OUT_DIR        (FFMPEG_VERSION picks the source release; default below)
#
# OUT_DIR gets: ffmpeg (ffmpeg.exe on Windows), LICENSE.md (FFmpeg's own), BUILD.txt (the version, the address of the
# source and the configure line). Runs on macOS, Linux and Windows (MSYS2 with a MinGW toolchain).
set -eu
version="${FFMPEG_VERSION:-9.1}"
work="${1:?usage: build.sh WORK_DIR OUT_DIR}"
out="${2:?usage: build.sh WORK_DIR OUT_DIR}"
source_url="https://ffmpeg.org/releases/ffmpeg-$version.tar.xz"
mkdir -p "$work" "$out"
work="$(cd "$work" && pwd)"
out="$(cd "$out" && pwd)"

cd "$work"
if [ ! -d "ffmpeg-$version" ]; then
    curl -fsSL -o "ffmpeg-$version.tar.xz" "$source_url"
    tar -xf "ffmpeg-$version.tar.xz"
fi
cd "ffmpeg-$version"

# Every audio decoder FFmpeg has of its own: the names between "audio codecs" and "subtitles" in its list (PCM and
# ADPCM are in that stretch). The outside libraries' decoders come after and are left out.
audio="$(awk '
    /\/\* audio codecs \*\// { on = 1 }
    /\/\* subtitles \*\//    { on = 0 }
    on && /^extern const FFCodec ff_.*_decoder;/ { sub(/^extern const FFCodec ff_/, ""); sub(/_decoder;.*/, ""); print }
' libavcodec/allcodecs.c | paste -sd, -)"
[ -n "$audio" ] || { echo "no audio decoders found in libavcodec/allcodecs.c: FFmpeg's list changed" >&2; exit 1; }

extra=""
case "$(uname -s)" in
    Darwin) extra="--extra-cflags=-mmacosx-version-min=11.0 --extra-ldflags=-mmacosx-version-min=11.0" ;;
    Linux) extra="--extra-ldflags=-static" ;;
    MINGW* | MSYS*) extra="--extra-ldflags=-static" ;;
esac
# (FFMPEG_CONFIGURE_EXTRA: more flags for one platform, such as a cross compiler)
configure="--disable-autodetect --disable-doc --disable-debug --disable-network \
--disable-shared --enable-static \
--disable-ffplay --disable-ffprobe --disable-avdevice \
--disable-encoders --enable-encoder=pcm_f32le,mjpeg \
--disable-muxers --enable-muxer=pcm_f32le,image2pipe \
--disable-decoders --enable-decoder=$audio,mjpeg,png,bmp,gif,webp,tiff \
--disable-filters --enable-filter=aresample,crop,scale \
--disable-protocols --enable-protocol=file,pipe \
--disable-hwaccels --disable-indevs --disable-outdevs \
$extra ${FFMPEG_CONFIGURE_EXTRA:-}"

# shellcheck disable=SC2086
./configure $configure
jobs="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)"
make -j"$jobs"

exe=ffmpeg
[ -f ffmpeg.exe ] && exe=ffmpeg.exe
if ./"$exe" -hide_banner -buildconf | grep -E -- '--enable-(gpl|nonfree|version3)'; then
    echo "this build has a GPL, version 3 or nonfree part: it must not be shipped" >&2
    exit 1
fi
./"$exe" -hide_banner -version | grep -q "LGPL version 2.1 or later" || ./"$exe" -hide_banner -L | grep -q "GNU Lesser General Public" || {
    echo "this build doesn't say it is LGPL" >&2
    exit 1
}

cp "$exe" "$out/$exe"
strip "$out/$exe" 2>/dev/null || true
cp LICENSE.md "$out/LICENSE.md"
cp COPYING.LGPLv2.1 "$out/COPYING.LGPLv2.1"
{
    echo "FFmpeg $version, built for the SongFu song engine"
    echo "Source: $source_url"
    echo "Licence: LGPL version 2.1 or later (LICENSE.md and COPYING.LGPLv2.1 beside this file)"
    echo "Changes to the source: none"
    echo "Configure line:"
    echo "./configure $configure" | tr -s ' '
} > "$out/BUILD.txt"
echo "built $out/$exe ($(wc -c < "$out/$exe" | tr -d ' ') bytes)"
