#!/usr/bin/env bash
# Fetch the pinned D2 binary for the current Linux amd64/arm64 host.
set -euo pipefail

cd "$(dirname "$0")/.."
VERSION="v0.12.0"
ARCH="$(uname -m)"
case "$ARCH" in
  x86_64|amd64) ASSET="d2-${VERSION}-linux-amd64.tar.gz"; SUM="8daa31858e841345798c8b1ab54ef815f07b3f4318f39e764784d23178124001" ;;
  aarch64|arm64) ASSET="d2-${VERSION}-linux-arm64.tar.gz"; SUM="fe0223eaa34336154766bbf945507cab79abfc91c8ad0f9a94f08fd4ec8d1ef5" ;;
  *) echo "unsupported architecture: $ARCH" >&2; exit 1 ;;
esac

DEST="target/package/d2-${VERSION}"
mkdir -p target/package
if [ ! -x "${DEST}/bin/d2" ]; then
  curl -L --fail --silent --show-error \
    -o "target/package/${ASSET}" \
    "https://github.com/d2lang/d2/releases/download/${VERSION}/${ASSET}"
  echo "${SUM}  target/package/${ASSET}" | sha256sum -c -
  rm -rf "$DEST"
  mkdir -p "$DEST"
  tar -xzf "target/package/${ASSET}" -C "$DEST" --strip-components=1
fi
cp "${DEST}/LICENSE.txt" "target/package/D2-LICENSE.txt"
echo "${DEST}/bin/d2"
