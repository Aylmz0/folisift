#!/usr/bin/env bash
# Install a released Folisift Linux binary with its verified sidecars.
set -euo pipefail

say() { printf '%s\n' "$*" >&2; }
fail() { say "error: $*"; exit 1; }

os="$(uname -s)"
[ "$os" = "Linux" ] || fail "prebuilt archives are currently Linux-only; build from source for $os"

case "$(uname -m)" in
  x86_64|amd64) arch="x86_64" ;;
  aarch64|arm64) arch="aarch64" ;;
  *) fail "unsupported architecture: $(uname -m)" ;;
esac

prefix="${FOLISIFT_PREFIX:-$HOME/.local}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

archive="${FOLISIFT_ARCHIVE:-}"
if [ -n "$archive" ]; then
  [ -f "$archive" ] || fail "local archive not found: ${archive}"
  name="$(basename "$archive")"
  sha_file="${FOLISIFT_ARCHIVE_SHA256:-${archive}.sha256}"
  [ -f "$sha_file" ] || fail "archive checksum not found: ${sha_file}"
  cp "$archive" "${tmp}/${name}"
  cp "$sha_file" "${tmp}/${name}.sha256"
else
  tag="${FOLISIFT_VERSION:-}"
  if [ -z "$tag" ]; then
    tag="$(curl -fsSL https://api.github.com/repos/Aylmz0/folisift/releases/latest \
      | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' \
      | head -n 1)"
    [ -n "$tag" ] || fail "could not resolve the latest release; set FOLISIFT_VERSION"
  fi
  case "$tag" in
    v*) ;;
    *) tag="v${tag}" ;;
  esac
  version="${tag#v}"

  name="folisift-v${version}-linux-${arch}.tar.gz"
  base="${FOLISIFT_BASE_URL:-https://github.com/Aylmz0/folisift/releases/download}"
  url="${base}/${tag}/${name}"
  say "Installing ${name}"
  say "  from ${url}"
  say "  into ${prefix}/lib/folisift"
  curl -fL --retry 3 --silent --show-error -o "${tmp}/${name}" "${url}"
  curl -fL --retry 3 --silent --show-error -o "${tmp}/${name}.sha256" "${url}.sha256"
fi

(
  cd "$tmp"
  sha256sum -c "${name}.sha256"
)

mkdir -p "${prefix}/lib/folisift" "${prefix}/bin"
rm -rf "${prefix:?}/lib/folisift"/*
tar -xzf "${tmp}/${name}" -C "${prefix}/lib/folisift" --strip-components=1

manifest="${prefix}/lib/folisift/SIDECARS.sha256"
[ -f "$manifest" ] || fail "archive has no SIDECARS.sha256; refusing to install unverified sidecars"
(
  cd "${prefix}/lib/folisift"
  sha256sum -c --strict SIDECARS.sha256
)

chmod +x "${prefix}/lib/folisift/folisift"
ln -sfn "${prefix}/lib/folisift/folisift" "${prefix}/bin/folisift"

say ""
say "Installed ${name}."
say "  binary: ${prefix}/bin/folisift"
if [ -f "${prefix}/lib/folisift/SIDECARS.txt" ]; then
  while IFS= read -r line; do
    case "$line" in
      "artifact: "*) say "  ${line#artifact: }" ;;
    esac
  done < "${prefix}/lib/folisift/SIDECARS.txt"
fi
say "  docs:   https://github.com/Aylmz0/folisift/blob/main/docs/install.md"
case ":${PATH}:" in
  *":${prefix}/bin:"*) ;;
  *) say "Add ${prefix}/bin to PATH, then run: folisift doctor" ;;
esac
