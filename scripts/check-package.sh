#!/usr/bin/env bash
# Smoke-test the packaged archive from a clean directory.
set -euo pipefail

cd "$(dirname "$0")/.."
MODEL_NAME="$(scripts/sidecar-pins.sh model-name)"
ARCHIVE="${FOLISIFT_ARCHIVE:-$(ls -1t target/package/folisift-v*-linux-*.tar.gz | head -1)}"
[ -f "$ARCHIVE" ] || { echo "package check failed: archive not found: $ARCHIVE" >&2; exit 1; }
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
tar -xzf "$ARCHIVE" -C "$TMP"
BIN="$(find "$TMP" -maxdepth 2 -type f -name folisift | head -1)"
ROOT="$(dirname "$BIN")"

for required in SIDECARS.sha256 SIDECARS.txt libpdfium.so d2 "models/${MODEL_NAME}/manifest.json" tessdata; do
  [ -e "${ROOT}/${required}" ] || {
    echo "package check failed: missing ${required}" >&2
    exit 1
  }
done
find "${ROOT}/tessdata" -name '*.traineddata' -print -quit | grep -q . || {
  echo "package check failed: no OCR traineddata bundled" >&2
  exit 1
}
(
  cd "$ROOT"
  sha256sum -c --strict SIDECARS.sha256 >/dev/null
)
"$BIN" --version

mkdir -p "$TMP/workspace"
(
  cd "$TMP/workspace"
  env \
    FOLISIFT_PDFIUM_DIR="$ROOT" \
    FOLISIFT_D2="$ROOT/d2" \
    FOLISIFT_MODEL_DIR="$ROOT/models/${MODEL_NAME}" \
    FOLISIFT_TESSDATA_DIR="$ROOT/tessdata" \
    "$BIN" doctor >"$TMP/doctor.json"
)
python3 - "$TMP/doctor.json" <<'PY'
import json, sys
report = json.load(open(sys.argv[1]))
checks = {check["name"]: check for check in report["checks"]}
assert report["ok"], report
assert checks["pdfium"]["ok"], checks["pdfium"]
assert checks["d2"]["ok"], checks["d2"]
assert checks["semantic-model"]["verified"], checks["semantic-model"]
assert checks["ocr"]["tessdata_ok"], checks["ocr"]
print(
    "package check passed:",
    "pdfium, d2, semantic-model and OCR tessdata verified;",
    f"ocr available={checks['ocr']['available']}",
)
PY
