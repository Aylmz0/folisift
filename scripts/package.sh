#!/usr/bin/env bash
# Build a Linux x86_64 release archive with the binary and PDFium sidecar.
set -euo pipefail

cd "$(dirname "$0")/.."

VERSION="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])')"
ARCH="$(uname -m)"
NAME="folisift-v${VERSION}-linux-${ARCH}"
STAGE="target/package/${NAME}"

cargo build --release -p folisift-cli --features ocr-tesseract

rm -rf "$STAGE"
mkdir -p "$STAGE"
cp target/release/folisift "$STAGE/"
cp -R styles domains "$STAGE/"
mkdir -p "$STAGE/templates"
cp -R templates/fonts "$STAGE/templates/"
cp LICENSE THIRD_PARTY_NOTICES.md PDFIUM-LICENSE.txt "$STAGE/"

TESSDATA="${FOLISIFT_TESSDATA_DIR:-data/tessdata}"
if [ -f "${TESSDATA}/tur.traineddata" ]; then
  mkdir -p "$STAGE/tessdata"
  cp "${TESSDATA}/tur.traineddata" "$STAGE/tessdata/"
  (cd "$STAGE/tessdata" && sha256sum tur.traineddata > tur.traineddata.sha256)
else
  echo "warning: verified tur.traineddata not found at ${TESSDATA}; local OCR will be unavailable" >&2
fi

MODEL_DIR="${FOLISIFT_MODEL_DIR:-models/potion-multilingual-128M-int8}"
if [ -d "${MODEL_DIR}" ]; then
  mkdir -p "$STAGE/models"
  cp -R "${MODEL_DIR}" "$STAGE/models/"
else
  echo "error: semantic model not found at ${MODEL_DIR}; set FOLISIFT_MODEL_DIR" >&2
  exit 1
fi

D2="${FOLISIFT_D2:-}"
if [ -z "${D2}" ] && [ -x "target/package/d2-v0.12.0/bin/d2" ]; then
  D2="target/package/d2-v0.12.0/bin/d2"
fi
if [ -n "${D2}" ] && [ -x "${D2}" ]; then
  D2_VERSION="$("${D2}" --version 2>&1 | tr -d '\r')"
  if [ "${D2_VERSION}" != "v0.12.0" ]; then
    echo "error: D2 version ${D2_VERSION} does not match pinned v0.12.0" >&2
    exit 1
  fi
  cp "${D2}" "$STAGE/d2"
  if [ -f target/package/D2-LICENSE.txt ]; then
    cp target/package/D2-LICENSE.txt "$STAGE/D2-LICENSE.txt"
  elif [ -f target/package/d2-v0.12.0/LICENSE.txt ]; then
    cp target/package/d2-v0.12.0/LICENSE.txt "$STAGE/D2-LICENSE.txt"
  fi
elif [ "${ALLOW_NO_D2:-0}" = "1" ]; then
  echo "warning: D2 not found; archive has no diagram engine (ALLOW_NO_D2=1)" >&2
else
  echo "error: D2 is required for a complete archive; set FOLISIFT_D2 or run scripts/fetch-d2.sh" >&2
  exit 1
fi

PDFIUM="${FOLISIFT_PDFIUM_DIR:-target/release/deps}"
if [ -f "${PDFIUM}/libpdfium.so" ]; then
  cp "${PDFIUM}/libpdfium.so" "$STAGE/"
elif [ "${ALLOW_NO_PDFIUM:-0}" = "1" ]; then
  echo "warning: libpdfium.so not found in ${PDFIUM}; archive has no sidecar (ALLOW_NO_PDFIUM=1)" >&2
else
  echo "error: libpdfium.so is required for a runnable archive; set FOLISIFT_PDFIUM_DIR or ALLOW_NO_PDFIUM=1 for a dev-only archive" >&2
  exit 1
fi

tar -C target/package -czf "target/package/${NAME}.tar.gz" "$NAME"
(
  cd target/package
  sha256sum "${NAME}.tar.gz" > "${NAME}.tar.gz.sha256"
)

echo "target/package/${NAME}.tar.gz"
echo "target/package/${NAME}.tar.gz.sha256"
