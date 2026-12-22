#!/usr/bin/env bash
# Fetch the pinned PDFium sidecar for the current Linux host and record its hash.
set -euo pipefail

cd "$(dirname "$0")/.."
VERSION="$(scripts/sidecar-pins.sh pdfium-version)"
SLUG="$(scripts/sidecar-pins.sh pdfium-slug)"
ARCH="$(uname -m)"
case "${VERSION}:${ARCH}" in
  chromium/8193:x86_64|chromium/8193:amd64)
    ASSET="pdfium-linux-x64.tgz"
    URL="https://github.com/run-llama/pdfium-binaries/releases/download/chromium%2F8193/pdfium-linux-x64.tgz"
    SUM="710f32f225a40161fe08d0abadb900661a85a7995ce618d7e56825ec6521df75"
    PLATFORM="pdfium-linux-x64"
    ;;
  *)
    echo "error: no pinned PDFium archive hash for ${VERSION} on ${ARCH}; update scripts/fetch-pdfium.sh" >&2
    exit 1
    ;;
esac

CACHE="${PDFIUM_CACHE_DIR:-$HOME/.cache/pdfium-rs}/${SLUG}/${PLATFORM}"
mkdir -p target/package
if [ ! -f "${CACHE}/lib/libpdfium.so" ] || [ ! -d "${CACHE}/include" ]; then
  curl -fsSL --retry 3 -o "target/package/${ASSET}" "${URL}"
  echo "${SUM}  target/package/${ASSET}" | sha256sum -c -
  mkdir -p "${CACHE}"
  tar -xzf "target/package/${ASSET}" -C "${CACHE}"
fi
sha256sum "${CACHE}/lib/libpdfium.so" | cut -d' ' -f1 > "target/package/pdfium-${SLUG}.sha256"
echo "${CACHE}/lib/libpdfium.so"
