#!/usr/bin/env bash
# Download a full static FFmpeg/ffprobe pair used only to generate verification fixtures.
# The sidecar under test is still the minimal LGPLv2.1+ binary built by build-ffmpeg.sh.
set -euo pipefail

ARCH="$(uname -m)"
if [[ "$ARCH" == "arm64" || "$ARCH" == "aarch64" ]]; then
  ZIP_NAME="darwin_arm64.zip"
  ZIP_SHA256="b2da44a8169c4d09a97db996250690c3346f72e4795521d23d3dbb1e72421207"
  INNER_DIR="darwin_arm64"
else
  ZIP_NAME="darwin.zip"
  ZIP_SHA256="70fd5b21cb37b6ea97c8b584cf76b3cc6a90179831c9c269811b9716c28605fb"
  INNER_DIR="darwin"
fi

DEST="${RUNNER_TEMP:-/tmp}/fixture-ffmpeg"
mkdir -p "$DEST"
ZIP_PATH="${DEST}/${ZIP_NAME}"
URL="https://github.com/zackees/ffmpeg_bins/raw/main/v8.0/${ZIP_NAME}"

echo "==> Downloading fixture FFmpeg (${ZIP_NAME})"
curl -fsSL --retry 5 --retry-delay 2 -o "$ZIP_PATH" "$URL"
echo "${ZIP_SHA256}  ${ZIP_PATH}" | shasum -a 256 -c -
unzip -o "$ZIP_PATH" -d "$DEST"
chmod +x "${DEST}/${INNER_DIR}/ffmpeg" "${DEST}/${INNER_DIR}/ffprobe"

if [[ -n "${GITHUB_PATH:-}" ]]; then
  echo "${DEST}/${INNER_DIR}" >> "$GITHUB_PATH"
else
  export PATH="${DEST}/${INNER_DIR}:${PATH}"
fi

"${DEST}/${INNER_DIR}/ffmpeg" -version | head -n 1
"${DEST}/${INNER_DIR}/ffprobe" -version | head -n 1
