# V6 cross-release verification

Date: 2026-11-27. Baseline: v0.24.0 / schema 19 / 41 tools.

## Automated checks

- `cargo fmt --all -- --check`: pass.
- `cargo clippy --workspace --all-targets -- -D warnings`: pass.
- `cargo test --workspace`: pass (all unit and integration suites).
- `cargo clippy -p folisift-cli --all-targets --features ocr-tesseract -- -D warnings`: pass.
- `cargo test -p folisift-cli --features ocr-tesseract`: pass.
- `make feedback-v6`: portable rows PASS; external rows report
  `FOLISIFT_V6_WORKSPACE is not set` and are not run against the immutable
  evidence snapshot.
- `git ls-files 'sources/*.pdf'`: empty.
- Backup → restore drill on a disposable guide: hash-verified pass.

## Integration observations

- A checked build with `--all-gates` now emits a typed `GateReport`, keeps the
  official PDF untouched on failure and exposes all independent failures.
  A production `pd0-pd1` probe reaches `rendered-artifact: pass`,
  `page-budget: pass`, `config: pass` after the final audit expectation fix.
  Its `visual` gate still reports unresolved decisions because the checked-in
  visual audit has not been reviewed for the current candidate set; this is a
  content decision, not an engine failure.
- Native TOC destinations are read through the pinned PDFium sidecar; the
  `pd0-pd1` draft exposes 42 internal GoTo links.
- The production checks in §10 of the remediation plan remain a maintainer
  staging task with a writable copy and human sign-off. No 10/10 score is
  claimed.

## Release contract

Final workspace version is `0.27.0`; MCP schema is 22 with 43 tools. The three
planned MINOR steps were implemented as one working-tree close-out; the tag and
installer release remain the maintainer's responsibility.
