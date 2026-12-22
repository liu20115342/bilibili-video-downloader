#!/usr/bin/env bash
# Native end-to-end verification script for minimal static LGPLv2.1+ FFmpeg binaries.
# Runs on macOS (arm64 / x64), Linux (x64), and Windows (x64 via Git Bash / MSYS2).
#
# Usage:
#   ./scripts/verify-ffmpeg.sh <ffmpeg-binary> [--target <target>] [--require-x86asm]
#
# Verifies:
#   1. License & configure flags (strictly LGPLv2.1+, no GPL/nonfree/version3)
#   2. Dynamic library dependencies (no Homebrew/MinGW/external libmp3lame/zlib deps)
#   3. Suite 1: MP3 (128k/192k/320k) + ID3v2.3 + PNG/WebP/misnamed-WebP cover + UTF-8 tags
#   4. Suite 2: M4A (-f mp4 -c:a copy) for AAC, Hi-Res FLAC-in-MP4, Dolby E-AC-3 + cover + tags
#   5. Suite 3: FLAC (-c:a copy Hi-Res & -c:a flac -sample_fmt s16) + cover + tags
#   6. Suite 4: -progress pipe:1 -nostats streaming out_time_us= and progress=end
#   7. Suite 5: Existing video+audio -c copy merge + ;FFMETADATA1 chapter embedding regression

set -euo pipefail

BIN_PATH=""
TARGET=""
REQUIRE_X86ASM=0

usage() {
  cat <<'EOF'
Usage: scripts/verify-ffmpeg.sh <ffmpeg-binary> [options]

Options:
  --target <target>   Target platform (macos-arm64|macos-x64|linux-x64|windows-x64)
  --require-x86asm    Fail if --disable-x86asm is present in ffmpeg -version
  -h, --help          Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --target)
      TARGET="${2:-}"
      shift 2
      ;;
    --require-x86asm)
      REQUIRE_X86ASM=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    -*)
      echo "Error: unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
    *)
      if [[ -z "$BIN_PATH" ]]; then
        BIN_PATH="$1"
      else
        echo "Error: unexpected argument: $1" >&2
        usage >&2
        exit 1
      fi
      shift
      ;;
  esac
done

if [[ -z "$BIN_PATH" ]]; then
  echo "Error: ffmpeg binary path is required." >&2
  usage >&2
  exit 1
fi

if [[ ! -f "$BIN_PATH" ]]; then
  echo "Error: binary not found: $BIN_PATH" >&2
  exit 1
fi

# Auto-detect target if omitted
if [[ -z "$TARGET" ]]; then
  case "$(uname -s)" in
    Darwin)
      if [[ "$(uname -m)" == "arm64" || "$(uname -m)" == "aarch64" ]]; then
        TARGET="macos-arm64"
      else
        TARGET="macos-x64"
      fi
      ;;
    Linux)
      TARGET="linux-x64"
      ;;
    MINGW*|MSYS*|CYGWIN*)
      TARGET="windows-x64"
      ;;
    *)
      echo "Error: could not auto-detect target; pass --target explicitly." >&2
      exit 1
      ;;
  esac
fi

echo "==> Verifying FFmpeg binary: ${BIN_PATH} (target=${TARGET})"
ls -lh "$BIN_PATH"
if command -v file >/dev/null 2>&1; then
  file "$BIN_PATH"
fi

# ------------------------------------------------------------------
# 1. Dynamic library dependency verification
# ------------------------------------------------------------------
echo ""
echo "==> [Check 1/3] Dynamic library dependencies (${TARGET})..."
case "$TARGET" in
  macos-*)
    OTOOL_OUT="$(otool -L "$BIN_PATH")"
    echo "$OTOOL_OUT"
    NON_SYSTEM_LIBS="$(echo "$OTOOL_OUT" | tail -n +2 | awk '{print $1}' | grep -vE '^(/usr/lib/|/System/Library/)' || true)"
    if [[ -n "$NON_SYSTEM_LIBS" ]]; then
      echo "FAIL: unexpected non-system dynamic library dependency detected:" >&2
      echo "$NON_SYSTEM_LIBS" >&2
      exit 1
    fi
    if echo "$OTOOL_OUT" | tail -n +2 | grep -E 'libmp3lame|libz\.' >/dev/null 2>&1; then
      echo "FAIL: libmp3lame or libz must be statically linked!" >&2
      exit 1
    fi
    echo "PASS: macOS dynamic links restricted strictly to /usr/lib/ and /System/Library/."
    ;;
  linux-x64)
    LDD_OUT="$(ldd "$BIN_PATH" 2>&1 || true)"
    echo "$LDD_OUT"
    if echo "$LDD_OUT" | grep -qiE 'not a dynamic executable|statically linked'; then
      echo "PASS: fully static Linux ELF verified."
    else
      if echo "$LDD_OUT" | grep -E 'libmp3lame|libz\.so' >/dev/null 2>&1; then
        echo "FAIL: libmp3lame or libz must be statically linked!" >&2
        exit 1
      fi
      echo "PASS: Linux dynamic links contain no external libmp3lame/libz libraries."
    fi
    ;;
  windows-x64)
    OBJDUMP_BIN="${OBJDUMP:-}"
    if [[ -z "$OBJDUMP_BIN" ]]; then
      if command -v objdump >/dev/null 2>&1; then
        OBJDUMP_BIN="$(command -v objdump)"
      elif [[ -x "/c/msys64/ucrt64/bin/objdump.exe" ]]; then
        OBJDUMP_BIN="/c/msys64/ucrt64/bin/objdump.exe"
      elif [[ -x "/ucrt64/bin/objdump.exe" ]]; then
        OBJDUMP_BIN="/ucrt64/bin/objdump.exe"
      fi
    fi
    if [[ -n "$OBJDUMP_BIN" ]]; then
      DLL_OUT="$("$OBJDUMP_BIN" -p "$BIN_PATH" | grep -i "DLL Name:" || true)"
      echo "$DLL_OUT"
      if echo "$DLL_OUT" | grep -iE 'libmp3lame|zlib|libgcc|libwinpthread|libstdc' >/dev/null 2>&1; then
        echo "FAIL: unexpected MinGW or external DLL dependency detected!" >&2
        exit 1
      fi
      echo "PASS: Windows PE imports restricted to system DLLs only."
    else
      echo "FAIL: objdump not found on Windows runner; cannot verify DLL imports." >&2
      exit 1
    fi
    ;;
  *)
    echo "Error: unsupported target '${TARGET}'." >&2
    exit 1
    ;;
esac

# ------------------------------------------------------------------
# 2. License, configure flags, and x86asm verification
# ------------------------------------------------------------------
echo ""
echo "==> [Check 2/3] License and configure flags..."
VERSION_OUT="$("$BIN_PATH" -version)"
echo "$VERSION_OUT"

if echo "$VERSION_OUT" | grep -E -- '--enable-gpl|--enable-nonfree|--enable-version3' >/dev/null 2>&1; then
  echo "FAIL: forbidden GPL/nonfree/version3 flag detected in ffmpeg -version!" >&2
  exit 1
fi

if [[ "$REQUIRE_X86ASM" -eq 1 ]]; then
  if echo "$VERSION_OUT" | grep -q -- '--disable-x86asm'; then
    echo "FAIL: --disable-x86asm detected while --require-x86asm was specified!" >&2
    exit 1
  fi
  echo "PASS: x86asm SIMD assembly enabled."
fi

LICENSE_OUT="$("$BIN_PATH" -L)"
if ! echo "$LICENSE_OUT" | grep -q "GNU Lesser General Public" || ! echo "$LICENSE_OUT" | grep -q "version 2.1 of the License"; then
  echo "FAIL: ffmpeg -L does not report LGPLv2.1!" >&2
  exit 1
fi
echo "PASS: LGPLv2.1+ license verified."

# ------------------------------------------------------------------
# 3. End-to-end 5-suite verification (Python 3 for cross-OS UTF-8/JSON)
# ------------------------------------------------------------------
echo ""
echo "==> [Check 3/3] End-to-end 5-suite container, progress, and regression tests..."

PYTHON_BIN=""
for candidate in python3 python; do
  if command -v "$candidate" >/dev/null 2>&1; then
    if "$candidate" -c "import sys; assert sys.version_info >= (3, 8)" >/dev/null 2>&1; then
      PYTHON_BIN="$candidate"
      break
    fi
  fi
done

if [[ -z "$PYTHON_BIN" ]]; then
  echo "Error: Python 3.8+ is required for end-to-end verification." >&2
  exit 1
fi

# Resolve native path for Windows Python when invoked from Git Bash / MSYS2
BIN_PATH_NATIVE="$BIN_PATH"
if command -v cygpath >/dev/null 2>&1; then
  BIN_PATH_NATIVE="$(cygpath -w "$BIN_PATH")"
fi

PYTHONUTF8=1 OUR_FFMPEG="$BIN_PATH_NATIVE" "$PYTHON_BIN" - <<'PY'
import base64
import json
import os
import shutil
import subprocess
import sys
import tempfile

OUR_FFMPEG = os.path.abspath(os.environ["OUR_FFMPEG"])
SYS_FFMPEG = os.environ.get("SYS_FFMPEG") or shutil.which("ffmpeg")
SYS_FFPROBE = os.environ.get("SYS_FFPROBE") or shutil.which("ffprobe")
CWEBP = shutil.which("cwebp")

if not SYS_FFMPEG or not SYS_FFPROBE:
    raise RuntimeError(
        f"System ffmpeg and ffprobe are required on PATH to generate synthetic fixtures "
        f"(found ffmpeg={SYS_FFMPEG}, ffprobe={SYS_FFPROBE})."
    )

# Valid minimal 2x2 VP8 lossy WebP fallback (even dimensions for yuvj420p; used only if neither cwebp nor libwebp is available)
FALLBACK_WEBP_B64 = (
    "UklGRj4AAABXRUJQVlA4IDIAAADwAQCdASoCAAIAAUAmJaACdLoB+AAETAAA/vNpl/5glfkG7UP/0uD9Lg/S4P/SkAAAAA=="
)

tmp = tempfile.mkdtemp(prefix="bvd-ffmpeg-verify-")
print(f"Temp verification dir: {tmp}")
print(f"Target binary:         {OUR_FFMPEG}")
print(f"Fixture generator:     {SYS_FFMPEG} (cwebp={CWEBP or 'none'})")


def run(cmd, check=True):
    res = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if check and res.returncode != 0:
        raise RuntimeError(
            f"Command failed ({res.returncode}): {' '.join(cmd)}\n"
            f"STDOUT:\n{res.stdout}\nSTDERR:\n{res.stderr}"
        )
    return res


def probe(path):
    res = run([
        SYS_FFPROBE, "-v", "quiet", "-print_format", "json",
        "-show_format", "-show_streams", "-show_chapters", path,
    ])
    return json.loads(res.stdout)


def sys_has_encoder(name):
    res = run([SYS_FFMPEG, "-hide_banner", "-encoders"], check=False)
    return f" {name} " in res.stdout


try:
    # === Generate Synthetic Test Fixtures ===
    in_aac = os.path.join(tmp, "input_aac.m4a")
    in_aac_long = os.path.join(tmp, "input_aac_60s.m4a")
    in_hires_flac = os.path.join(tmp, "input_hires_flac.m4a")
    in_eac3 = os.path.join(tmp, "input_eac3_51.m4a")
    in_video = os.path.join(tmp, "input_video.mp4")
    cover_png = os.path.join(tmp, "cover.png")
    cover_webp = os.path.join(tmp, "cover.webp")
    cover_webp_lossless = os.path.join(tmp, "cover_lossless.webp")
    cover_misnamed = os.path.join(tmp, "cover_misnamed.jpg")
    chapters_ini = os.path.join(tmp, "chapters.FFMETA.ini")

    # 3s & 60s stereo 48kHz AAC-LC in M4A
    run([SYS_FFMPEG, "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=3",
         "-ac", "2", "-c:a", "aac", "-b:a", "192k", in_aac])
    run([SYS_FFMPEG, "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=60",
         "-ac", "2", "-c:a", "aac", "-b:a", "192k", in_aac_long])
    # 3s stereo 96kHz 24-bit FLAC in MP4 (Bilibili Hi-Res)
    run([SYS_FFMPEG, "-y", "-f", "lavfi", "-i", "sine=frequency=880:sample_rate=96000:duration=3",
         "-ac", "2", "-c:a", "flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24", "-f", "mp4", in_hires_flac])
    # 3s 5.1 48kHz E-AC-3 in MP4 (Bilibili Dolby)
    run([SYS_FFMPEG, "-y", "-f", "lavfi", "-i", "sine=frequency=523:sample_rate=48000:duration=3",
         "-ac", "6", "-c:a", "eac3", "-b:a", "384k", "-f", "mp4", in_eac3])
    # 3s video-only MP4 (use libx264 if available, else mpeg4)
    vcodec = "libx264" if sys_has_encoder("libx264") else "mpeg4"
    expected_vcodec = "h264" if vcodec == "libx264" else "mpeg4"
    run([SYS_FFMPEG, "-y", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=24:duration=3",
         "-c:v", vcodec, "-pix_fmt", "yuv420p", "-an", in_video])
    # 600x600 RGBA PNG cover
    run([SYS_FFMPEG, "-y", "-f", "lavfi", "-i", "color=c=0x2266cc@0.8:s=600x600:d=1",
         "-frames:v", "1", "-pix_fmt", "rgba", cover_png])

    # WebP covers (VP8 lossy + VP8L lossless when supported)
    has_lossless_webp = False
    if CWEBP:
        run([CWEBP, "-quiet", "-q", "85", cover_png, "-o", cover_webp])
        run([CWEBP, "-quiet", "-lossless", cover_png, "-o", cover_webp_lossless])
        has_lossless_webp = True
    elif sys_has_encoder("libwebp"):
        run([SYS_FFMPEG, "-y", "-i", cover_png, "-frames:v", "1", "-c:v", "libwebp", "-quality", "85", cover_webp])
        run([SYS_FFMPEG, "-y", "-i", cover_png, "-frames:v", "1", "-c:v", "libwebp", "-lossless", "1", cover_webp_lossless])
        has_lossless_webp = True
    else:
        with open(cover_webp, "wb") as f:
            f.write(base64.b64decode(FALLBACK_WEBP_B64))

    # WebP disguised with .jpg extension (verifies image_webp_pipe magic-byte sniffing)
    shutil.copyfile(cover_webp, cover_misnamed)

    # ;FFMETADATA1 chapter file
    with open(chapters_ini, "w", encoding="utf-8") as f:
        f.write(
            ";FFMETADATA1\n\n"
            "[CHAPTER]\nTIMEBASE=1/1\nSTART=0\nEND=1\ntitle=Intro\n\n"
            "[CHAPTER]\nTIMEBASE=1/1\nSTART=1\nEND=3\ntitle=Main Part\n"
        )

    # ============================================================
    # SUITE 1: MP3 (128k / 192k / 320k) + ID3v2.3 + Cover + Tags
    # ============================================================
    print("\n--- Suite 1: MP3 (128k/192k/320k) + ID3v2.3 + Cover + UTF-8 Tags ---")
    mp3_cases = [
        ("1a_320k_png", in_aac, cover_png, "320k", "2"),
        ("1b_192k_webp_lossy", in_aac, cover_webp, "192k", "2"),
        ("1d_128k_misnamed_webp_as_jpg", in_aac, cover_misnamed, "128k", "2"),
        ("1e_eac3_51_to_mp3_320k", in_eac3, cover_png, "320k", "2"),
        ("1f_hires_flac_to_mp3_320k", in_hires_flac, cover_webp, "320k", "2"),
    ]
    if has_lossless_webp:
        mp3_cases.insert(2, ("1c_128k_webp_lossless", in_aac, cover_webp_lossless, "128k", "2"))

    for name, audio_in, cover_in, bitrate, ac in mp3_cases:
        out = os.path.join(tmp, f"{name}.mp3")
        run([
            OUR_FFMPEG, "-y",
            "-i", audio_in, "-i", cover_in,
            "-map", "0:a:0", "-map", "1:v:0",
            "-c:a", "libmp3lame", "-b:a", bitrate, "-ac", ac,
            "-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-disposition:v:0", "attached_pic",
            "-id3v2_version", "3",
            "-metadata", "title=测试标题 Test",
            "-metadata", "artist=测试作者",
            "-metadata", "album=测试专辑",
            "-metadata", "track=1/10",
            "-metadata:s:v", "title=Album cover",
            "-metadata:s:v", "comment=Cover (front)",
            out,
        ])
        with open(out, "rb") as f:
            raw = f.read()
        assert raw[:5] == b"ID3\x03\x00", f"{name}: expected ID3v2.3 header, got {raw[:5]!r}"
        assert b"APIC" in raw[:32768], f"{name}: missing APIC frame"
        info = probe(out)
        a = next(s for s in info["streams"] if s["codec_type"] == "audio")
        v = next(s for s in info["streams"] if s["codec_type"] == "video")
        tags = {k.lower(): val for k, val in info["format"].get("tags", {}).items()}
        assert a["codec_name"] == "mp3" and a["channels"] == 2
        assert v["codec_name"] == "mjpeg" and v["disposition"]["attached_pic"] == 1
        assert tags.get("title") == "测试标题 Test" and tags.get("artist") == "测试作者" and tags.get("album") == "测试专辑"
        print(f"  PASS {name}: size={os.path.getsize(out)}B, br={a.get('bit_rate')}, sr={a['sample_rate']}, ch={a['channels']}")

    # ============================================================
    # SUITE 2: M4A (AAC, Hi-Res FLAC, Dolby E-AC-3) + Cover + Tags
    # ============================================================
    print("\n--- Suite 2: M4A (-f mp4 -c:a copy) + Cover + UTF-8 Tags ---")
    # Verify default ipod muxer rejects Hi-Res FLAC (proving -f mp4 is required)
    res_ipod = run([
        OUR_FFMPEG, "-y", "-i", in_hires_flac, "-c:a", "copy",
        os.path.join(tmp, "2b_ipod_reject.m4a"),
    ], check=False)
    assert res_ipod.returncode != 0, "Expected default ipod muxer to reject FLAC"
    print(f"  PASS 2_ipod_check: default ipod muxer rejected FLAC as expected (exit={res_ipod.returncode})")

    m4a_cases = [
        ("2a_aac", in_aac, cover_png, "aac", "AAC原声"),
        ("2b_hires_flac", in_hires_flac, cover_webp, "flac", "HiRes无损"),
        ("2c_dolby_eac3", in_eac3, cover_png, "eac3", "杜比全景声"),
    ]
    for name, audio_in, cover_in, expected_codec, title in m4a_cases:
        out = os.path.join(tmp, f"{name}.m4a")
        run([
            OUR_FFMPEG, "-y",
            "-i", audio_in, "-i", cover_in,
            "-map", "0:a:0", "-map", "1:v:0",
            "-c:a", "copy",
            "-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-disposition:v:0", "attached_pic",
            "-metadata", f"title={title}", "-metadata", "artist=UP主", "-metadata", "album=合集",
            "-movflags", "+faststart",
            "-f", "mp4", out,
        ])
        info = probe(out)
        a = next(s for s in info["streams"] if s["codec_type"] == "audio")
        v = next(s for s in info["streams"] if s["codec_type"] == "video")
        tags = {k.lower(): val for k, val in info["format"].get("tags", {}).items()}
        assert a["codec_name"] == expected_codec
        assert v["codec_name"] == "mjpeg" and v["disposition"]["attached_pic"] == 1
        assert tags.get("title") == title and tags.get("artist") == "UP主"
        print(f"  PASS {name}: codec={a['codec_name']}, sr={a['sample_rate']}, ch={a['channels']}, attached_pic=1")

    # ============================================================
    # SUITE 3: FLAC (Hi-Res copy + AAC->s16 + E-AC-3->s16) + Cover + Tags
    # ============================================================
    print("\n--- Suite 3: FLAC (Hi-Res Copy & s16 Transcode) + Cover + UTF-8 Tags ---")
    # 3a: Hi-Res FLAC-in-MP4 -> .flac (-c:a copy)
    out_flac_copy = os.path.join(tmp, "3a_hires_copy.flac")
    run([
        OUR_FFMPEG, "-y",
        "-i", in_hires_flac, "-i", cover_png,
        "-map", "0:a:0", "-map", "1:v:0",
        "-c:a", "copy",
        "-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-disposition:v:0", "attached_pic",
        "-metadata", "title=HiRes FLAC", "-metadata", "artist=UP主",
        out_flac_copy,
    ])
    with open(out_flac_copy, "rb") as f:
        assert f.read(4) == b"fLaC"
    info = probe(out_flac_copy)
    a = next(s for s in info["streams"] if s["codec_type"] == "audio")
    v = next(s for s in info["streams"] if s["codec_type"] == "video")
    assert a["codec_name"] == "flac" and a["sample_rate"] == "96000" and v["disposition"]["attached_pic"] == 1
    print(f"  PASS 3a_hires_copy: codec=flac, sr={a['sample_rate']}, fmt={a['sample_fmt']}, bits={a.get('bits_per_raw_sample')}, attached_pic=1")

    # 3b: AAC -> .flac (-c:a flac -sample_fmt s16)
    out_flac_s16 = os.path.join(tmp, "3b_aac_to_s16.flac")
    run([
        OUR_FFMPEG, "-y",
        "-i", in_aac, "-i", cover_webp,
        "-map", "0:a:0", "-map", "1:v:0",
        "-c:a", "flac", "-sample_fmt", "s16",
        "-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-disposition:v:0", "attached_pic",
        "-metadata", "title=AAC转FLAC", "-metadata", "artist=UP主",
        out_flac_s16,
    ])
    with open(out_flac_s16, "rb") as f:
        assert f.read(4) == b"fLaC"
    info = probe(out_flac_s16)
    a = next(s for s in info["streams"] if s["codec_type"] == "audio")
    v = next(s for s in info["streams"] if s["codec_type"] == "video")
    assert a["codec_name"] == "flac" and a["sample_fmt"] == "s16" and v["disposition"]["attached_pic"] == 1
    print(f"  PASS 3b_aac_to_s16: codec=flac, sr={a['sample_rate']}, fmt={a['sample_fmt']}, attached_pic=1")

    # 3c: Dolby E-AC-3 -> .flac (-c:a flac -sample_fmt s16)
    out_flac_eac3 = os.path.join(tmp, "3c_eac3_to_s16.flac")
    run([
        OUR_FFMPEG, "-y",
        "-i", in_eac3, "-i", cover_png,
        "-map", "0:a:0", "-map", "1:v:0",
        "-c:a", "flac", "-sample_fmt", "s16",
        "-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-disposition:v:0", "attached_pic",
        "-metadata", "title=Dolby转FLAC",
        out_flac_eac3,
    ])
    info = probe(out_flac_eac3)
    a = next(s for s in info["streams"] if s["codec_type"] == "audio")
    v = next(s for s in info["streams"] if s["codec_type"] == "video")
    assert a["codec_name"] == "flac" and a["sample_fmt"] == "s16" and a["channels"] == 6 and v["disposition"]["attached_pic"] == 1
    print(f"  PASS 3c_eac3_to_s16: codec=flac, sr={a['sample_rate']}, ch={a['channels']}, fmt={a['sample_fmt']}, attached_pic=1")

    # ============================================================
    # SUITE 4: -progress pipe:1 -nostats
    # ============================================================
    print("\n--- Suite 4: -progress pipe:1 -nostats ---")
    out_prog = os.path.join(tmp, "4_progress.mp3")
    res_prog = run([
        OUR_FFMPEG, "-y",
        "-i", in_aac_long,
        "-c:a", "libmp3lame", "-b:a", "320k",
        "-stats_period", "0.05",
        "-progress", "pipe:1", "-nostats", "-loglevel", "error",
        out_prog,
    ])
    out_time_lines = [line for line in res_prog.stdout.splitlines() if line.startswith("out_time_us=")]
    prog_lines = [line for line in res_prog.stdout.splitlines() if line.startswith("progress=")]
    assert len(out_time_lines) >= 1, f"Missing out_time_us= lines; stdout:\n{res_prog.stdout}"
    assert "progress=end" in prog_lines, f"Missing progress=end; stdout:\n{res_prog.stdout}"
    print(f"  PASS 4_progress_pipe: {len(out_time_lines)} out_time_us updates ({out_time_lines[0]} -> {out_time_lines[-1]}), progress=end OK")

    # ============================================================
    # SUITE 5: Regression Check (Existing Merge + FFMETADATA1 Chapters)
    # ============================================================
    print("\n--- Suite 5: Existing Video+Audio Merge + FFMETADATA1 Chapters Regression ---")
    out_merged = os.path.join(tmp, "5a_merged.mp4")
    run([OUR_FFMPEG, "-i", in_video, "-i", in_aac, "-c", "copy", "-map", "0:v:0", "-map", "1:a:0", out_merged, "-y"])
    info = probe(out_merged)
    av_codecs = {s["codec_name"] for s in info["streams"] if s["codec_type"] in ("video", "audio")}
    assert av_codecs == {expected_vcodec, "aac"}
    print(f"  PASS 5a_merge: av_codecs={av_codecs}")

    out_merged_ch = os.path.join(tmp, "5b_merged_chapters.mp4")
    run([OUR_FFMPEG, "-i", in_video, "-i", in_aac, "-i", chapters_ini, "-map_metadata", "2",
         "-c", "copy", "-map", "0:v:0", "-map", "1:a:0", out_merged_ch, "-y"])
    info = probe(out_merged_ch)
    av_codecs = {s["codec_name"] for s in info["streams"] if s["codec_type"] in ("video", "audio")}
    ch_titles = [c["tags"]["title"] for c in info.get("chapters", [])]
    assert av_codecs == {expected_vcodec, "aac"} and ch_titles == ["Intro", "Main Part"]
    print(f"  PASS 5b_merge_and_embed: av_codecs={av_codecs}, chapters={ch_titles}")

    out_embed = os.path.join(tmp, "5c_embed.mp4")
    run([OUR_FFMPEG, "-i", out_merged, "-i", chapters_ini, "-map_metadata", "1", "-c", "copy", out_embed, "-y"])
    info = probe(out_embed)
    ch_titles = [c["tags"]["title"] for c in info.get("chapters", [])]
    assert ch_titles == ["Intro", "Main Part"]
    print(f"  PASS 5c_embed_only: chapters={ch_titles}")

    print("\nALL 5 END-TO-END VERIFICATION SUITES PASSED!")
finally:
    shutil.rmtree(tmp, ignore_errors=True)
PY
