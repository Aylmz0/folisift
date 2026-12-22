#!/usr/bin/env bash
# Fixture test for scripts/sidecars.py: real artifacts are not required.
set -euo pipefail

cd "$(dirname "$0")/.."
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
ROOT="$TMP/root"
mkdir -p "$ROOT/models/demo" "$ROOT/tessdata"
printf 'folisift-binary\n' > "$ROOT/folisift"
printf 'pdfium\n' > "$ROOT/libpdfium.so"
printf 'd2\n' > "$ROOT/d2"
printf 'weights\n' > "$ROOT/models/demo/model.bin"
printf 'ocr\n' > "$ROOT/tessdata/tur.traineddata"
MODEL_HASH="$(sha256sum "$ROOT/models/demo/model.bin" | cut -d' ' -f1)"
MODEL_BYTES="$(stat -c %s "$ROOT/models/demo/model.bin")"
printf '{"files":{"model.bin":{"sha256":"%s","bytes":%s}}}\n' \
  "$MODEL_HASH" "$MODEL_BYTES" > "$ROOT/models/demo/manifest.json"

python3 scripts/sidecars.py write --root "$ROOT" \
  --artifact "folisift=file:folisift:0.0.0-test" \
  --artifact "pdfium=file:libpdfium.so:chromium/test" \
  --artifact "d2=file:d2:v0.0.0" \
  --artifact "model=dir:models/demo:demo" \
  --artifact "ocr=dir:tessdata:tesseract-tur" >/dev/null
python3 scripts/sidecars.py verify --root "$ROOT" >/dev/null

printf 'tampered\n' > "$ROOT/d2"
if python3 scripts/sidecars.py verify --root "$ROOT" >/dev/null 2>&1; then
  echo "sidecar check failed: tampered artifact was accepted" >&2
  exit 1
fi
printf 'd2\n' > "$ROOT/d2"
python3 scripts/sidecars.py verify --root "$ROOT" >/dev/null

if python3 scripts/sidecars.py write --root "$ROOT" \
  --artifact "missing=file:does-not-exist:1" >/dev/null 2>&1; then
  echo "sidecar check failed: missing artifact was accepted" >&2
  exit 1
fi

printf '{"files":{"model.bin":{"sha256":"0000"}}}\n' > "$ROOT/models/demo/manifest.json"
if python3 scripts/sidecars.py write --root "$ROOT" \
  --artifact "model=dir:models/demo:demo" >/dev/null 2>&1; then
  echo "sidecar check failed: wrong model manifest hash was accepted" >&2
  exit 1
fi

rm -f "$ROOT/SIDECARS.sha256"
if python3 scripts/sidecars.py verify --root "$ROOT" >/dev/null 2>&1; then
  echo "sidecar check failed: missing manifest was accepted" >&2
  exit 1
fi

echo "sidecar manifest check passed"
