#!/usr/bin/env bash
# Build a Linux release archive with the binary and every verified sidecar.
set -euo pipefail

cd "$(dirname "$0")/.."

say() { printf '%s\n' "$*" >&2; }
fail() { say "error: $*"; exit 1; }

VERSION="$(scripts/sidecar-pins.sh binary-version)"
D2_VERSION="$(scripts/sidecar-pins.sh d2-version)"
PDFIUM_VERSION="$(scripts/sidecar-pins.sh pdfium-version)"
PDFIUM_SLUG="$(scripts/sidecar-pins.sh pdfium-slug)"
MODEL_NAME="$(scripts/sidecar-pins.sh model-name)"
ARCH="$(uname -m)"
NAME="folisift-v${VERSION}-linux-${ARCH}"
STAGE="target/package/${NAME}"

verify_hash() {
  local file="$1" manifest="$2" label="$3" hint="$4"
  [ -f "$file" ] || fail "${label} artifact is missing: ${file}"
  [ -f "$manifest" ] || fail "${label} hash manifest is missing: ${manifest}; ${hint}"
  local expected actual
  expected="$(tr -d '[:space:]' < "$manifest")"
  [ -n "$expected" ] || fail "${label} hash manifest is empty: ${manifest}"
  actual="$(sha256sum "$file" | cut -d' ' -f1)"
  [ "$expected" = "$actual" ] ||
    fail "${label} hash mismatch for ${file}: expected ${expected}, got ${actual}"
}

BIN="${FOLISIFT_BIN:-}"
if [ -z "$BIN" ]; then
  cargo build --release -p folisift-cli --features ocr-tesseract
  BIN="target/release/folisift"
fi
[ -x "$BIN" ] || fail "folisift binary is missing or not executable: ${BIN}"

rm -rf "$STAGE"
mkdir -p "$STAGE"
cp "$BIN" "$STAGE/"
cp -R styles domains "$STAGE/"
mkdir -p "$STAGE/templates"
cp -R templates/fonts "$STAGE/templates/"
cp LICENSE THIRD_PARTY_NOTICES.md PDFIUM-LICENSE.txt "$STAGE/"

ARTIFACTS=("folisift=file:folisift:${VERSION}")

TESSDATA="${FOLISIFT_TESSDATA_DIR:-data/tessdata}"
OCR_FILES=()
if [ -d "$TESSDATA" ]; then
  for trained in "$TESSDATA"/*.traineddata; do
    [ -f "$trained" ] || continue
    [ -f "${trained}.sha256" ] ||
      fail "OCR manifest is missing: ${trained}.sha256; record the verified hash next to the asset"
    (cd "$TESSDATA" && sha256sum -c "$(basename "$trained").sha256")
    OCR_FILES+=("$trained")
  done
fi
if [ "${#OCR_FILES[@]}" -gt 0 ]; then
  mkdir -p "$STAGE/tessdata"
  OCR_LANGS=()
  for trained in "${OCR_FILES[@]}"; do
    cp "$trained" "$STAGE/tessdata/"
    OCR_LANGS+=("$(basename "$trained" .traineddata)")
  done
  ARTIFACTS+=("ocr=dir:tessdata:tesseract-$(IFS=,; echo "${OCR_LANGS[*]}")")
elif [ "${ALLOW_NO_OCR:-0}" = "1" ]; then
  say "warning: offline OCR assets not found at ${TESSDATA}; archive has no OCR assets (ALLOW_NO_OCR=1)"
else
  fail "offline OCR assets are missing from ${TESSDATA}; add verified <language>.traineddata + .sha256 or set FOLISIFT_TESSDATA_DIR"
fi

MODEL_DIR="${FOLISIFT_MODEL_DIR:-models/${MODEL_NAME}}"
[ -d "$MODEL_DIR" ] || fail "semantic model is missing: ${MODEL_DIR}; set FOLISIFT_MODEL_DIR or run scripts/prepare-model2vec.sh"
[ -f "${MODEL_DIR}/manifest.json" ] || fail "semantic model manifest is missing: ${MODEL_DIR}/manifest.json"
mkdir -p "$STAGE/models"
cp -R "$MODEL_DIR" "$STAGE/models/${MODEL_NAME}"
ARTIFACTS+=("model=dir:models/${MODEL_NAME}:${MODEL_NAME}")

D2="${FOLISIFT_D2:-}"
if [ -z "$D2" ] && [ -x "target/package/d2-${D2_VERSION}/bin/d2" ]; then
  D2="target/package/d2-${D2_VERSION}/bin/d2"
fi
if [ -n "$D2" ] && [ -x "$D2" ]; then
  FOUND_D2_VERSION="$("$D2" --version 2>&1 | tr -d '\r')"
  [ "$FOUND_D2_VERSION" = "$D2_VERSION" ] ||
    fail "D2 version ${FOUND_D2_VERSION} does not match pinned ${D2_VERSION} (from D2_VERSION)"
  verify_hash "$D2" "${FOLISIFT_D2_MANIFEST:-target/package/d2-${D2_VERSION}.sha256}" "D2" "run scripts/fetch-d2.sh"
  cp "$D2" "$STAGE/d2"
  if [ -f target/package/D2-LICENSE.txt ]; then
    cp target/package/D2-LICENSE.txt "$STAGE/D2-LICENSE.txt"
  elif [ -f "target/package/d2-${D2_VERSION}/LICENSE.txt" ]; then
    cp "target/package/d2-${D2_VERSION}/LICENSE.txt" "$STAGE/D2-LICENSE.txt"
  fi
  ARTIFACTS+=("d2=file:d2:${D2_VERSION}")
elif [ "${ALLOW_NO_D2:-0}" = "1" ]; then
  say "warning: D2 not found; archive has no diagram engine (ALLOW_NO_D2=1)"
else
  fail "D2 is required for a complete archive; set FOLISIFT_D2 or run scripts/fetch-d2.sh"
fi

PDFIUM="${FOLISIFT_PDFIUM_DIR:-target/release/deps}"
if [ -f "${PDFIUM}/libpdfium.so" ]; then
  verify_hash "${PDFIUM}/libpdfium.so" "${FOLISIFT_PDFIUM_MANIFEST:-target/package/pdfium-${PDFIUM_SLUG}.sha256}" "PDFium" "run scripts/fetch-pdfium.sh"
  cp "${PDFIUM}/libpdfium.so" "$STAGE/"
  ARTIFACTS+=("pdfium=file:libpdfium.so:${PDFIUM_VERSION}")
elif [ "${ALLOW_NO_PDFIUM:-0}" = "1" ]; then
  say "warning: libpdfium.so not found in ${PDFIUM}; archive has no sidecar (ALLOW_NO_PDFIUM=1)"
else
  fail "libpdfium.so is required for a runnable archive; set FOLISIFT_PDFIUM_DIR or run scripts/fetch-pdfium.sh"
fi

MANIFEST_ARGS=()
for artifact in "${ARTIFACTS[@]}"; do
  MANIFEST_ARGS+=(--artifact "$artifact")
done
python3 scripts/sidecars.py write --root "$STAGE" "${MANIFEST_ARGS[@]}"

tar -C target/package -czf "target/package/${NAME}.tar.gz" "$NAME"
(
  cd target/package
  sha256sum "${NAME}.tar.gz" > "${NAME}.tar.gz.sha256"
)

echo "target/package/${NAME}.tar.gz"
echo "target/package/${NAME}.tar.gz.sha256"
