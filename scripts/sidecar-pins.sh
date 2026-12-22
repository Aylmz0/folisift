#!/usr/bin/env bash
# Repository pins for release sidecars. Read them from the Rust sources so the
# package/install scripts never drift from the engine constants.
set -euo pipefail

sidecar_repo_root() {
  cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd
}

sidecar_const() {
  local file="$1" name="$2"
  local root
  root="$(sidecar_repo_root)"
  sed -n "s/^pub const ${name}: &str = \"\(.*\)\";$/\1/p" "${root}/${file}" | head -n 1
}

d2_version() {
  sidecar_const crates/folisift-render/src/diagram.rs D2_VERSION
}

pdfium_version() {
  sidecar_const crates/folisift-parse/src/pdfium.rs PDFIUM_VERSION
}

pdfium_cache_slug() {
  pdfium_version | tr '/' '_'
}

model_name() {
  sidecar_const crates/folisift-links/src/lib.rs DEFAULT_MODEL
}

ocr_language() {
  printf '%s\n' "${FOLISIFT_OCR_LANG:-tur}"
}

binary_version() {
  cargo metadata --no-deps --format-version 1 \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])'
}

require_value() {
  local label="$1" value="$2"
  if [ -z "$value" ]; then
    printf 'error: could not resolve %s from the repository sources\n' "$label" >&2
    return 1
  fi
  printf '%s\n' "$value"
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  case "${1:-}" in
    d2-version) require_value D2_VERSION "$(d2_version)" ;;
    pdfium-version) require_value PDFIUM_VERSION "$(pdfium_version)" ;;
    pdfium-slug) require_value PDFIUM_VERSION "$(pdfium_cache_slug)" ;;
    model-name) require_value DEFAULT_MODEL "$(model_name)" ;;
    ocr-language) ocr_language ;;
    binary-version) binary_version ;;
    *)
      printf 'usage: %s {d2-version|pdfium-version|pdfium-slug|model-name|ocr-language|binary-version}\n' "$0" >&2
      exit 2
      ;;
  esac
fi
