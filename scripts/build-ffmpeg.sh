#!/usr/bin/env bash
# Reproducible minimal static LGPLv2.1+ FFmpeg builder for bilibili-video-downloader.
#
# Supported targets:
#   - macos-arm64   -> com.lanyeeee.bilibili-video-downloader-ffmpeg-aarch64-apple-darwin
#   - macos-x64     -> com.lanyeeee.bilibili-video-downloader-ffmpeg-x86_64-apple-darwin
#   - linux-x64     -> com.lanyeeee.bilibili-video-downloader-ffmpeg-x86_64-unknown-linux-gnu
#   - windows-x64   -> com.lanyeeee.bilibili-video-downloader-ffmpeg-x86_64-pc-windows-msvc.exe
#
# License guarantee:
#   Strictly LGPLv2.1+ (FFmpeg LGPLv2.1+, LAME LGPLv2.1, zlib license).
#   NEVER enables --enable-gpl, --enable-nonfree, or --enable-version3.

set -euo pipefail

FFMPEG_VERSION="8.1.4"
FFMPEG_URL="https://ffmpeg.org/releases/ffmpeg-${FFMPEG_VERSION}.tar.xz"
FFMPEG_SHA256="8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac"

LAME_VERSION="3.100"
LAME_URL="https://downloads.sourceforge.net/project/lame/lame/${LAME_VERSION}/lame-${LAME_VERSION}.tar.gz"
LAME_SHA256="ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e"

ZLIB_VERSION="1.3.1"
ZLIB_URL="https://github.com/madler/zlib/releases/download/v${ZLIB_VERSION}/zlib-${ZLIB_VERSION}.tar.gz"
ZLIB_SHA256="9a93b2b7dfdac77ceba5a558a580e74667dd6fede4585b91eefb60f03b72df23"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

TARGET=""
OUTPUT_PATH=""
WORKDIR=""
OWN_WORKDIR=0
CACHE_DIR=""
KEEP_WORKDIR=0
ALLOW_NO_X86ASM=0

usage() {
  cat <<'EOF'
Usage: scripts/build-ffmpeg.sh --target <target> [options]

Targets:
  macos-arm64    Build for macOS Apple Silicon (aarch64-apple-darwin)
  macos-x64      Build for macOS Intel (x86_64-apple-darwin)
  linux-x64      Build static binary for Linux x86_64 (x86_64-unknown-linux-gnu)
  windows-x64    Build static binary for Windows x86_64 via MSYS2 MinGW-w64 (x86_64-pc-windows-msvc.exe)

Options:
  --output <path>     Output binary path (default: src-tauri/ffmpeg/<sidecar-name>)
  --workdir <path>    Temporary build directory (must not contain spaces; preserved on exit)
  --cache-dir <path>  Directory to cache downloaded source tarballs
  --keep-workdir      Keep temporary build directory after completion
  --allow-no-x86asm   Allow x86_64 build without nasm/yasm (disables x86asm SIMD)
  -h, --help          Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --target)
      TARGET="${2:-}"
      shift 2
      ;;
    --output)
      OUTPUT_PATH="${2:-}"
      shift 2
      ;;
    --workdir)
      WORKDIR="${2:-}"
      shift 2
      ;;
    --cache-dir)
      CACHE_DIR="${2:-}"
      shift 2
      ;;
    --keep-workdir)
      KEEP_WORKDIR=1
      shift
      ;;
    --allow-no-x86asm)
      ALLOW_NO_X86ASM=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Error: unknown argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

if [[ -z "$TARGET" ]]; then
  echo "Error: --target is required." >&2
  usage >&2
  exit 1
fi

case "$TARGET" in
  macos-arm64)
    DEFAULT_BIN_NAME="com.lanyeeee.bilibili-video-downloader-ffmpeg-aarch64-apple-darwin"
    ;;
  macos-x64)
    DEFAULT_BIN_NAME="com.lanyeeee.bilibili-video-downloader-ffmpeg-x86_64-apple-darwin"
    ;;
  linux-x64)
    DEFAULT_BIN_NAME="com.lanyeeee.bilibili-video-downloader-ffmpeg-x86_64-unknown-linux-gnu"
    ;;
  windows-x64)
    DEFAULT_BIN_NAME="com.lanyeeee.bilibili-video-downloader-ffmpeg-x86_64-pc-windows-msvc.exe"
    ;;
  *)
    echo "Error: unsupported target '$TARGET'." >&2
    usage >&2
    exit 1
    ;;
esac

if [[ -z "$OUTPUT_PATH" ]]; then
  OUTPUT_PATH="${REPO_ROOT}/src-tauri/ffmpeg/${DEFAULT_BIN_NAME}"
fi

if [[ -z "$WORKDIR" ]]; then
  WORKDIR="$(mktemp -d "/tmp/bvd-ffmpeg-build-${TARGET}.XXXXXX")"
  OWN_WORKDIR=1
fi

if [[ "$WORKDIR" == *" "* ]]; then
  echo "Error: --workdir ('$WORKDIR') must not contain spaces (autotools/libtool/zlib fail on spaced prefixes)." >&2
  exit 1
fi

if [[ -z "$CACHE_DIR" ]]; then
  CACHE_DIR="/tmp/bvd-ffmpeg-src-cache"
fi

cleanup() {
  if [[ "$OWN_WORKDIR" -eq 1 && "$KEEP_WORKDIR" -eq 0 && -d "$WORKDIR" ]]; then
    rm -rf "$WORKDIR"
  fi
}
trap cleanup EXIT

detect_nproc() {
  if command -v nproc >/dev/null 2>&1; then
    nproc
  elif command -v sysctl >/dev/null 2>&1; then
    sysctl -n hw.ncpu
  else
    echo 4
  fi
}

sha256_file() {
  local file="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$file" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$file" | awk '{print $1}'
  else
    echo "Error: neither sha256sum nor shasum found." >&2
    exit 1
  fi
}

fetch_and_verify() {
  local url="$1"
  local filename="$2"
  local expected_sha="$3"
  local dest="${CACHE_DIR}/${filename}"

  mkdir -p "$CACHE_DIR"
  if [[ -f "$dest" ]]; then
    local actual
    actual="$(sha256_file "$dest")"
    if [[ "$actual" == "$expected_sha" ]]; then
      echo "==> Using cached ${filename} (SHA-256 verified)"
      return 0
    fi
    echo "==> Cached ${filename} checksum mismatch (${actual}), re-downloading..."
    rm -f "$dest"
  fi

  echo "==> Downloading ${filename}..."
  local tmp_file
  tmp_file="$(mktemp "${CACHE_DIR}/${filename}.tmp.XXXXXX")"
  if ! curl -fsSL --retry 3 --retry-delay 2 -o "$tmp_file" "$url"; then
    rm -f "$tmp_file"
    echo "Error: failed to download ${filename} from ${url}" >&2
    exit 1
  fi
  local actual
  actual="$(sha256_file "$tmp_file")"
  if [[ "$actual" != "$expected_sha" ]]; then
    rm -f "$tmp_file"
    echo "Error: SHA-256 mismatch for ${filename}: expected ${expected_sha}, got ${actual}" >&2
    exit 1
  fi
  mv -f "$tmp_file" "$dest"
  echo "==> Verified ${filename} (${actual})"
}

NPROC="$(detect_nproc)"
PREFIX="${WORKDIR}/prefix"
mkdir -p "$PREFIX/include" "$PREFIX/lib" "$WORKDIR/zlib" "$WORKDIR/lame" "$WORKDIR/ffmpeg"
PREFIX_COMPILER="$PREFIX"
if [[ "$TARGET" == "windows-x64" ]] && command -v cygpath >/dev/null 2>&1; then
  PREFIX_COMPILER="$(cygpath -m "$PREFIX")"
fi

echo "==> Target:        ${TARGET}"
echo "==> Output:        ${OUTPUT_PATH}"
echo "==> Workdir:       ${WORKDIR}"
echo "==> Parallel jobs: ${NPROC}"
echo "==> Versions:      FFmpeg ${FFMPEG_VERSION}, LAME ${LAME_VERSION}, zlib ${ZLIB_VERSION}"

fetch_and_verify "$ZLIB_URL"   "zlib-${ZLIB_VERSION}.tar.gz"     "$ZLIB_SHA256"
fetch_and_verify "$LAME_URL"   "lame-${LAME_VERSION}.tar.gz"     "$LAME_SHA256"
fetch_and_verify "$FFMPEG_URL" "ffmpeg-${FFMPEG_VERSION}.tar.xz" "$FFMPEG_SHA256"

tar -xf "${CACHE_DIR}/zlib-${ZLIB_VERSION}.tar.gz"     -C "${WORKDIR}/zlib"   --strip-components=1
tar -xf "${CACHE_DIR}/lame-${LAME_VERSION}.tar.gz"     -C "${WORKDIR}/lame"   --strip-components=1
tar -xf "${CACHE_DIR}/ffmpeg-${FFMPEG_VERSION}.tar.xz" -C "${WORKDIR}/ffmpeg" --strip-components=1

HOST_OS="$(uname -s)"
HOST_ARCH="$(uname -m)"

# Configure target-specific compiler/linker/cross-compile flags
CC_BIN=""
EXTRA_CFLAGS=""
EXTRA_LDFLAGS=""
EXTRA_LIBS=""
LAME_HOST_FLAGS=()
FFMPEG_PLATFORM_FLAGS=()
STRIP_CMD=()
FFMPEG_BIN_NAME="ffmpeg"
CAN_EXECUTE=1

case "$TARGET" in
  macos-arm64)
    CC_BIN="clang"
    ARCH_FLAGS="-arch arm64 -mmacosx-version-min=11.0"
    EXTRA_CFLAGS="-O2 ${ARCH_FLAGS}"
    EXTRA_LDFLAGS="${ARCH_FLAGS} -Wl,-dead_strip"
    LAME_HOST_FLAGS=(--host=arm-apple-darwin)
    FFMPEG_PLATFORM_FLAGS=(
      --cc="$CC_BIN"
      --arch=aarch64
      --target-os=darwin
      --enable-pthreads
    )
    if [[ "$HOST_ARCH" != "arm64" && "$HOST_ARCH" != "aarch64" ]]; then
      LAME_HOST_FLAGS+=(--build="${HOST_ARCH}-apple-darwin")
      FFMPEG_PLATFORM_FLAGS+=(--enable-cross-compile)
      CAN_EXECUTE=0
    fi
    STRIP_CMD=(strip -x)
    ;;
  macos-x64)
    CC_BIN="clang"
    ARCH_FLAGS="-arch x86_64 -mmacosx-version-min=10.15"
    EXTRA_CFLAGS="-O2 ${ARCH_FLAGS}"
    EXTRA_LDFLAGS="${ARCH_FLAGS} -Wl,-dead_strip"
    LAME_HOST_FLAGS=(--host=x86_64-apple-darwin)
    FFMPEG_PLATFORM_FLAGS=(
      --cc="$CC_BIN"
      --arch=x86_64
      --target-os=darwin
      --enable-pthreads
    )
    if [[ "$HOST_ARCH" != "x86_64" ]]; then
      LAME_HOST_FLAGS+=(--build="arm-apple-darwin")
      FFMPEG_PLATFORM_FLAGS+=(--enable-cross-compile)
      CAN_EXECUTE=0
    fi
    if ! command -v nasm >/dev/null 2>&1 && ! command -v yasm >/dev/null 2>&1; then
      if [[ "$ALLOW_NO_X86ASM" -eq 1 ]]; then
        echo "==> Warning: neither nasm nor yasm found; disabling x86asm for macos-x64 (--allow-no-x86asm)"
        FFMPEG_PLATFORM_FLAGS+=(--disable-x86asm)
      else
        echo "Error: nasm (or yasm) is required for macos-x64 x86_64 SIMD assembly. Install nasm or pass --allow-no-x86asm." >&2
        exit 1
      fi
    fi
    STRIP_CMD=(strip -x)
    ;;
  linux-x64)
    CC_BIN="gcc"
    EXTRA_CFLAGS="-O2 -ffunction-sections -fdata-sections"
    EXTRA_LDFLAGS="-static -Wl,--gc-sections"
    EXTRA_LIBS="-lpthread -lm"
    LAME_HOST_FLAGS=(--host=x86_64-unknown-linux-gnu)
    FFMPEG_PLATFORM_FLAGS=(
      --cc="$CC_BIN"
      --arch=x86_64
      --target-os=linux
      --enable-pthreads
      --pkg-config-flags=--static
    )
    if ! command -v nasm >/dev/null 2>&1 && ! command -v yasm >/dev/null 2>&1; then
      if [[ "$ALLOW_NO_X86ASM" -eq 1 ]]; then
        echo "==> Warning: neither nasm nor yasm found; disabling x86asm for linux-x64 (--allow-no-x86asm)"
        FFMPEG_PLATFORM_FLAGS+=(--disable-x86asm)
      else
        echo "Error: nasm (or yasm) is required for linux-x64 x86_64 SIMD assembly. Install nasm or pass --allow-no-x86asm." >&2
        exit 1
      fi
    fi
    STRIP_CMD=(strip --strip-unneeded)
    ;;
  windows-x64)
    CC_BIN="gcc"
    EXTRA_CFLAGS="-O2"
    EXTRA_LDFLAGS="-static -static-libgcc"
    EXTRA_LIBS="-lm"
    LAME_HOST_FLAGS=(--host=x86_64-w64-mingw32)
    FFMPEG_PLATFORM_FLAGS=(
      --cc="$CC_BIN"
      --arch=x86_64
      --target-os=mingw32
      --enable-w32threads
      --disable-pthreads
      --pkg-config-flags=--static
    )
    if ! command -v nasm >/dev/null 2>&1 && ! command -v yasm >/dev/null 2>&1; then
      if [[ "$ALLOW_NO_X86ASM" -eq 1 ]]; then
        echo "==> Warning: neither nasm nor yasm found; disabling x86asm for windows-x64 (--allow-no-x86asm)"
        FFMPEG_PLATFORM_FLAGS+=(--disable-x86asm)
      else
        echo "Error: nasm (or yasm) is required for windows-x64 x86_64 SIMD assembly. Install nasm or pass --allow-no-x86asm." >&2
        exit 1
      fi
    fi
    STRIP_CMD=(strip)
    FFMPEG_BIN_NAME="ffmpeg.exe"
    ;;
esac

echo "==> [1/3] Building static zlib ${ZLIB_VERSION}..."
(
  cd "${WORKDIR}/zlib"
  if [[ "$TARGET" == "windows-x64" ]]; then
    make -f win32/Makefile.gcc -j"$NPROC" CC="$CC_BIN" CFLAGS="-O2" libz.a
    cp zlib.h zconf.h "${PREFIX}/include/"
    cp libz.a "${PREFIX}/lib/"
  else
    CC="$CC_BIN" CFLAGS="$EXTRA_CFLAGS" LDFLAGS="$EXTRA_LDFLAGS" \
      ./configure --prefix="$PREFIX" --static
    make -j"$NPROC"
    make install
  fi
)

echo "==> [2/3] Building static LAME ${LAME_VERSION} (LGPLv2.1)..."
(
  cd "${WORKDIR}/lame"
  # Keep LAME compilation clean across modern Clang/GCC toolchains and strictly static.
  ./configure \
    --prefix="$PREFIX" \
    "${LAME_HOST_FLAGS[@]}" \
    --enable-static \
    --disable-shared \
    --disable-frontend \
    --disable-gtktest \
    --disable-decoder \
    --disable-rpath \
    CC="$CC_BIN" \
    AR="ar" \
    RANLIB="ranlib" \
    CFLAGS="$EXTRA_CFLAGS" \
    LDFLAGS="$EXTRA_LDFLAGS"
  make -j"$NPROC"
  make install
)

# Ensure no dynamic libraries accidentally exist in $PREFIX/lib
rm -f "${PREFIX}/lib/"*.dylib "${PREFIX}/lib/"*.so* "${PREFIX}/lib/"*.dll* "${PREFIX}/lib/"*.la

echo "==> [3/3] Building minimal static LGPLv2.1+ FFmpeg ${FFMPEG_VERSION}..."
FFMPEG_CONFIGURE_FLAGS=(
  --prefix="$PREFIX_COMPILER"
  "${FFMPEG_PLATFORM_FLAGS[@]}"
  --enable-static
  --disable-shared
  --enable-small
  --disable-debug
  --disable-doc
  --disable-htmlpages
  --disable-manpages
  --disable-podpages
  --disable-txtpages
  --disable-programs
  --enable-ffmpeg
  --disable-everything
  --disable-autodetect
  --disable-network
  --disable-avdevice
  --enable-zlib
  --enable-libmp3lame
  --enable-protocol=file,pipe
  --enable-demuxer=mov,ffmetadata,image2,image2pipe,mjpeg,image_png_pipe,image_jpeg_pipe,image_webp_pipe,mp3,flac
  --enable-muxer=mp4,ipod,mp3,flac,ffmetadata,null
  --enable-decoder=aac,flac,eac3,ac3,mp3,mjpeg,png,webp
  --enable-encoder=libmp3lame,flac,mjpeg
  --enable-parser=aac,flac,mpegaudio,ac3,mjpeg,png,webp
  --enable-filter=aresample,aformat,anull,abuffer,abuffersink,scale,format,null,buffer,buffersink
  --extra-cflags="${EXTRA_CFLAGS} -I${PREFIX_COMPILER}/include"
  --extra-ldflags="${EXTRA_LDFLAGS} -L${PREFIX_COMPILER}/lib"
)

if [[ -n "$EXTRA_LIBS" ]]; then
  FFMPEG_CONFIGURE_FLAGS+=(--extra-libs="$EXTRA_LIBS")
fi

# Safety guard: assert GPL/nonfree flags are never present
for flag in "${FFMPEG_CONFIGURE_FLAGS[@]}"; do
  case "$flag" in
    *enable-gpl*|*enable-nonfree*|*enable-version3*)
      echo "Error: forbidden license flag detected: ${flag}" >&2
      exit 1
      ;;
  esac
done

(
  cd "${WORKDIR}/ffmpeg"
  ./configure "${FFMPEG_CONFIGURE_FLAGS[@]}"
  make -j"$NPROC"
  "${STRIP_CMD[@]}" "$FFMPEG_BIN_NAME"
)

mkdir -p "$(dirname "$OUTPUT_PATH")"
cp "${WORKDIR}/ffmpeg/${FFMPEG_BIN_NAME}" "$OUTPUT_PATH"
chmod +x "$OUTPUT_PATH"

echo ""
echo "==> Built: ${OUTPUT_PATH}"
ls -lh "$OUTPUT_PATH"
if command -v file >/dev/null 2>&1; then
  file "$OUTPUT_PATH"
fi

echo "==> Inspecting dynamic library dependencies..."
case "$TARGET" in
  macos-*)
    OTOOL_OUT="$(otool -L "$OUTPUT_PATH")"
    echo "$OTOOL_OUT"
    NON_SYSTEM_LIBS="$(echo "$OTOOL_OUT" | tail -n +2 | awk '{print $1}' | grep -vE '^(/usr/lib/|/System/Library/)' || true)"
    if [[ -n "$NON_SYSTEM_LIBS" ]]; then
      echo "Error: unexpected non-system dynamic library dependency detected:" >&2
      echo "$NON_SYSTEM_LIBS" >&2
      exit 1
    fi
    if echo "$OTOOL_OUT" | tail -n +2 | grep -E 'libmp3lame|libz\.' >/dev/null 2>&1; then
      echo "Error: libmp3lame or libz must be statically linked!" >&2
      exit 1
    fi
    ;;
  linux-x64)
    LDD_OUT="$(ldd "$OUTPUT_PATH" 2>&1 || true)"
    echo "$LDD_OUT"
    if echo "$LDD_OUT" | grep -qiE 'not a dynamic executable|statically linked'; then
      echo "Static ELF verified (no dynamic library dependencies)."
    else
      if echo "$LDD_OUT" | grep -E 'libmp3lame|libz\.so' >/dev/null 2>&1; then
        echo "Error: libmp3lame or libz must be statically linked!" >&2
        exit 1
      fi
    fi
    ;;
  windows-x64)
    if command -v objdump >/dev/null 2>&1; then
      DLL_OUT="$(objdump -p "$OUTPUT_PATH" | grep -i "DLL Name:" || true)"
      echo "$DLL_OUT"
      if echo "$DLL_OUT" | grep -iE 'libmp3lame|zlib|libgcc|libwinpthread|libstdc' >/dev/null 2>&1; then
        echo "Error: unexpected MinGW/external DLL dependency detected!" >&2
        exit 1
      fi
    fi
    ;;
esac

if [[ "$CAN_EXECUTE" -eq 1 ]]; then
  echo "==> Verifying license and configuration..."
  VERSION_OUT="$("$OUTPUT_PATH" -version)"
  echo "$VERSION_OUT"
  if echo "$VERSION_OUT" | grep -E -- '--enable-gpl|--enable-nonfree|--enable-version3' >/dev/null 2>&1; then
    echo "Error: GPL, nonfree, or version3 flag present in FFmpeg build!" >&2
    exit 1
  fi
  LICENSE_OUT="$("$OUTPUT_PATH" -L)"
  if ! echo "$LICENSE_OUT" | grep -q "GNU Lesser General Public" || ! echo "$LICENSE_OUT" | grep -q "version 2.1 of the License"; then
    echo "Error: FFmpeg license output does not report LGPLv2.1!" >&2
    exit 1
  fi
  echo "==> LGPLv2.1+ license verified."
else
  echo "==> Skipping runtime execution check (cross-compiled target '${TARGET}' on host '${HOST_OS}/${HOST_ARCH}')."
fi
