# Install and run

## Linux release (recommended)

```bash
curl -fsSL https://raw.githubusercontent.com/Aylmz0/folisift/main/scripts/install.sh | bash
folisift doctor
```

The installer downloads the latest Linux archive, verifies its SHA-256, and
then verifies every bundled sidecar against the archive's `SIDECARS.sha256`
before linking `~/.local/bin/folisift`. Set `FOLISIFT_PREFIX`,
`FOLISIFT_VERSION` or `FOLISIFT_BASE_URL` to override the defaults. Add
`~/.local/bin` to `PATH` if the installer asks.

To install a local archive (air-gapped or release staging):

```bash
FOLISIFT_ARCHIVE=target/package/folisift-v0.27.0-linux-x86_64.tar.gz \
FOLISIFT_PREFIX=/tmp/folisift-prefix ./scripts/install.sh
```

The archive contains:

```text
folisift              # CLI and MCP server
libpdfium.so          # source PDF/text extraction
d2                    # pinned v0.12.0, authoring only
models/               # int8 model2vec model for local semantic links
tessdata/             # offline OCR assets (verified traineddata)
SIDECARS.sha256       # per-file hashes for every bundled sidecar
SIDECARS.txt          # resolved artifact names and versions
LICENSE
D2-LICENSE.txt
THIRD_PARTY_NOTICES.md
styles/               # built-in style packs
domains/              # built-in domain profiles
templates/fonts/      # Inter and Noto fonts
```

A normal user does not need Rust, Python, Node, Graphviz or a separate D2
install. D2 is only used by `folisift diagram build`; `folisift build` embeds
committed SVG assets. The model is bundled for `folisift links` and hybrid
`search_source`; it is local inference only and the MCP server makes no
network call.

Manual archive verification:

```bash
tar -xzf folisift-v0.27.0-linux-x86_64.tar.gz
sha256sum -c folisift-v0.27.0-linux-x86_64.tar.gz.sha256
cd folisift-v0.27.0-linux-x86_64
sha256sum -c --strict SIDECARS.sha256
./folisift doctor
```

## Sidecar pins and manifests

`scripts/package.sh` refuses to build a release archive unless every sidecar
and its manifest is present and verified. Pins are read from the engine
sources, never duplicated in the scripts:

| Sidecar | Pin source | Verification manifest |
|---|---|---|
| `folisift` | `Cargo.toml` workspace version | archive `SIDECARS.sha256` |
| `libpdfium.so` | `PDFIUM_VERSION` in `crates/folisift-parse/src/pdfium.rs` | `target/package/pdfium-<slug>.sha256` (written by `scripts/fetch-pdfium.sh`) |
| `d2` | `D2_VERSION` in `crates/folisift-render/src/diagram.rs` | `target/package/d2-<version>.sha256` (written by `scripts/fetch-d2.sh`) |
| `models/potion-multilingual-128M-int8` | `DEFAULT_MODEL` in `crates/folisift-links/src/lib.rs` | the model's own `manifest.json` |
| `tessdata/<language>.traineddata` | traineddata files present in `FOLISIFT_TESSDATA_DIR` (engine supports `tur` and `eng`) | one `<language>.traineddata.sha256` per file |

Populate the local artifacts once:

```bash
./scripts/fetch-d2.sh          # verifies the pinned D2 archive, records the binary hash
./scripts/fetch-pdfium.sh      # verifies the pinned PDFium archive, records the library hash
./scripts/prepare-model2vec.sh # downloads once, writes the model manifest
# OCR: put verified traineddata in data/tessdata/ and record each hash:
(cd data/tessdata && for f in *.traineddata; do sha256sum "$f" > "$f.sha256"; done)
```

`make package` fails closed with a clear error when an artifact or manifest is
missing; it never invents a hash. `make sidecar-check` exercises the manifest
writer/verifier with fixtures, and `make package-check` verifies a built archive
and runs `doctor` against its extracted sidecars.

## OpenCode MCP

From the workspace root:

```bash
cd /path/to/workspace
opencode mcp add folisift -- folisift mcp
opencode mcp list
```

OpenCode V2 writes `mcp.servers` in the project config. The server inherits the
workspace as its `cwd`. The equivalent config is:

```jsonc
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "servers": {
      "folisift": {
        "type": "local",
        "command": ["folisift", "mcp"],
        "cwd": "/absolute/path/to/workspace"
      }
    },
  },
}
```

Use an absolute `command` path if `folisift` is not on `PATH`. Do not expose the
workspace to a server unless you trust the client. The MCP has no generative LLM call,
shell, network access or external D2 execution. The optional `links` tool uses
the bundled static embedding model locally; it does not download anything.

For a remote/HTTP client, use a loopback bind:

```bash
folisift mcp --root /path/to/workspace --http 127.0.0.1:8000
# endpoint: http://127.0.0.1:8000/mcp
```

Non-loopback binds require a bearer token:

```bash
export FOLISIFT_HTTP_TOKEN="$(head -c 32 /dev/urandom | base64)"
folisift mcp --root /path/to/workspace --http 0.0.0.0:8000
# Requests: Authorization: Bearer $FOLISIFT_HTTP_TOKEN
```

The HTTP token is a single shared secret; there is no user account, rate limit
or multi-user isolation yet.

## Source build

Requirements:

- Rust 1.92+
- PDFium for source parsing: `libpdfium.so`, `libpdfium.dylib` or `pdfium.dll`
- D2 v0.12.0 only for `diagram build`; `scripts/fetch-d2.sh` stages it

The pinned D2 release is `v0.12.0`. `scripts/fetch-d2.sh` verifies the GitHub
release checksum before staging it under `target/package/d2-v0.12.0/`:

| Platform | Asset | SHA-256 |
|---|---|---|
| Linux amd64 | `d2-v0.12.0-linux-amd64.tar.gz` | `8daa31858e841345798c8b1ab54ef815f07b3f4318f39e764784d23178124001` |
| Linux arm64 | `d2-v0.12.0-linux-arm64.tar.gz` | `fe0223eaa34336154766bbf945507cab79abfc91c8ad0f9a94f08fd4ec8d1ef5` |

```bash
cargo build --release
cargo test
cargo clippy --workspace --all-targets -- -D warnings
```

The default build is portable and has OCR disabled. Build the optional local
tesseract path with:

```bash
cargo build -p folisift-cli --features ocr-tesseract
```

`liteparse/tesseract` builds `tesseract-rs`; this target needs the native
tesseract build toolchain. Keep the normal release/acceptance gate on the
default feature set and run the OCR feature in its own CI job. Local OCR also
needs traineddata on the host (`FOLISIFT_TESSDATA_DIR`, `TESSDATA_PREFIX`,
`data/tessdata`, the installed sidecar next to the binary,
`~/.local/lib/folisift/tessdata` or the tesseract-rs build
cache); nothing is downloaded at runtime. `doctor` reports the resolved
directory, languages and `network:false`/`download:false`. For the CLI-only
HTTP OCR server path:

```bash
folisift insights --source sources/scan.pdf --ocr \
  --ocr-server-url http://127.0.0.1:8080
```

MCP `source_insights` never runs OCR, uses no server URL and makes no network
call; an explicit OCR request returns `OCR_UNAVAILABLE` with the CLI command as
the next step. OCR sidecars written by the CLI are read back through
`visual_read`.

Put the PDFium sidecar next to the binary or set `FOLISIFT_PDFIUM_DIR`. For a
development package:

```bash
make package
# target/package/folisift-v<version>-linux-<arch>.tar.gz
```

`make package` requires the pinned D2 binary (`FOLISIFT_D2` or
`target/package/d2-<version>/bin/d2`), the pinned PDFium library, the int8
semantic model and the offline OCR assets described above. The model may live
in the package sidecar, `~/.local/lib/folisift/models`,
`~/.local/share/folisift/models`, `$XDG_DATA_HOME/folisift/models`, the
workspace, or `FOLISIFT_MODEL_DIR`. Generate the development copy with:

```bash
./scripts/prepare-model2vec.sh
```

Set `FOLISIFT_MODEL_DIR` to use another model directory. The model is MIT and
is never committed; the release archive carries it as a sidecar.

## First workspace

```text
sources/       # your PDFs; never committed
guides/        # guide bundles
output/        # generated PDFs
data/cache/    # generated cache
styles/        # optional overrides; built-ins are embedded
domains/       # optional overrides; built-ins are embedded
```

```bash
mkdir -p sources guides output
folisift doctor
folisift workspace-info
```

The quickest path is the MCP `prepare_guide` tool. It analyzes sources,
scaffolds the guide and returns the read/write plan in one call.

## Platform status

| Platform | Binary | PDFium sidecar | Status |
|---|---|---|---|
| Linux x86_64 | archive | `libpdfium.so` | released |
| macOS arm64/x86_64 | source build | `libpdfium.dylib` | no archive yet |
| Windows x86_64 | source build | `pdfium.dll` | no archive yet |

The engine is platform-neutral; only the sidecar and archive smoke test differ.
A macOS/Windows archive is accepted only after `folisift doctor`, a fixture
build and `folisift audit` pass on that platform.

## Troubleshooting

```bash
folisift doctor
```

It checks PDFium, cache/output paths, guides, fonts, structure packs and the
optional D2 sidecar. For MCP connection errors, run `opencode mcp list` and
check that the `cwd` is the workspace root.
