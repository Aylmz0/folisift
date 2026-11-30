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

## Independent review follow-up

A second read-only review found real gaps after the first close-out. These were
closed with fresh subagents on `opencode-go/hy4-flash-free`:

- declaration scope mode separated from page-citation coverage; zero citations
  still fails, uncited pages are allowed in declaration mode, and
  `scope_declaration_passed` is reported separately;
- TODO markers replace placeholder prose and invented citations;
  `count_body_chars` ignores HTML comments and reports `todo_sections`;
- `prepare_guide` writes the derived plan and an empty schema-1 visual audit,
  preserves host content on repeats and reports staleness;
- digest-matching plans supply build expectations; stale/absent plans use the
  legacy behavior with an advisory;
- visual seed decisions are evidence-derived, apply preserves `seed` origin,
  stale digests reject apply/review and candidate reviews merge in one locked
  transaction;
- `fast` MCP profile now reports 14 tools and every profile has an exact
  inventory test;
- guide-plan review rejects stale digests on both hosts;
- TOC audit validates each expected entry's destination on the TOC page and
  all style templates use a consistent positional `columns` argument;
- harness runs a real targeted test per portable row and backup/restore covers
  `data/cache`;
- CLI/MCP candidate writes now use canonical per-source files under a
  guide/source lock, with an explicit derived-index rebuild command.

Remaining known limitation: the legacy numeric `audit.intentional_pages`
field still exempts a page on every source. Source-qualified exemptions with
reason and review provenance are available through `intentional_page_keys`;
they take precedence whenever present. This is a documented compatibility
behavior, not a silent claim of source-level precision.

The font-program probe resolves all observed PUA occurrences in `pd1` and
`pd3`, but 16/494 `pd4` occurrences remain `font-program=unresolved`. They stay
visible as markers; normalized layouts contain no raw PUA. Full WP0.6a
completion is not claimed. `Diagnostic::lint_pua_and_controls` is wired into
`build --check` as the `content-pua` gate.

## Release contract

Final workspace version is `0.27.0`; MCP schema is 22 with 43 tools. The three
planned MINOR steps were implemented as one working-tree close-out; the tag and
installer release remain the maintainer's responsibility.
