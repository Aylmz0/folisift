# Folisift agent contract

Folisift is a domain-agnostic study-guide production pipeline. It turns lecture
PDFs into paper-like, exam-oriented Turkish guides; the engine is shared and
each course lives in its own guide bundle under `guides/`.

## 1. North Star

Any course, any source, one engine; every guide is reproducible and auditable.

## 2. Project invariants and boundaries

- `sources/*.pdf` must never be committed. `sources/` is read-only local input.
- Never claim full coverage without `folisift build --check` passing; the v0.2
  gate also rejects empty sections.
- Do not invent facts, formulas, dates or page references.
- Label added clarifications with **Açıklayıcı not** in the guide.
- The design system stays stable across guides; deviations need an ADR.
- One guide bundle must be usable without changing another bundle.
- Guide config paths are relative to the guide directory. Do not hard-code a
  course name, a page count or a source path in the engine.
- No LLM call, shell execution or network access inside the MCP server.
- D2 is the single external diagram engine; it runs only in `diagram build`.
  Guide builds embed pre-generated SVG and never execute D2.
- Hosts write diagram JSON, never D2, SVG or Typst.
- Writes stay under `guides/`, `output/` and `data/`; `sources/` is read-only.
- The Rust binary loads `libpdfium.so` (or the platform equivalent) from its
  own directory. Set `FOLISIFT_PDFIUM_DIR` for a development copy. Do not add
  runtime extraction.
- Documentation is English. The generated guide content is Turkish.
- Commit with Conventional Commits and keep commits reviewable: one logical
  change per commit, tests and docs separate when they are not part of the
  same contract.
- Record a decision in `docs/adr/` when it changes a boundary, not when it
  merely renames a local variable.
- Generic engineering rules live in
  `~/orca-fleet/docs/standards/engineering.md`; do not restate them here.
- Git push/PR/merge/tag authority follows the fleet contract
  (`~/orca-fleet/config/shared/fleet-core.md` and the active role `SOUL.md`).

## 3. Verification gate and architecture entry

Run from the repository root, synchronously in the foreground before a PR:

```bash
CARGO_TARGET_DIR="$PWD/target" make verify
cargo test
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p folisift-cli --all-targets --features ocr-tesseract -- -D warnings
cargo fmt --all -- --check
```

`make verify` runs `check` (`build --guide pd0-pd1 --check`, including the v0.2
empty-section coverage gate) and `audit` against the built PDF. The OCR feature
clippy job uses a separate native tesseract toolchain; if it cannot run, report
the exact error. If any gate cannot run, say why in the handoff.

### Architecture map

- `crates/folisift-core` — config/schema, workspace path safety, scaffold,
  version.
- `crates/folisift-parse` — liteparse adapter, inventory, coverage,
  screenshots.
- `crates/folisift-render` — Markdown/directives to Typst PDF.
- `crates/folisift-build` — shared CLI/MCP build orchestration and gates.
- `crates/folisift-mcp` — stdio tools, resources and prompts.
- `crates/folisift-cli` — the `folisift` binary.
- `guides/<slug>/` — one self-contained bundle: `guide.md`, `config.json`,
  `assets/`, `data/`.
- `templates/`, `styles/` — paper/revision templates, palettes, fonts.
- `sources/` — local course PDFs, not tracked by git.
- `output/` — generated PDFs, tracked for review.

## 4. Where detail lives

| Topic | Read |
|---|---|
| Issue tracker workflow | `docs/agents/issue-tracker.md` |
| Triage and fleet labels | `docs/agents/triage-labels.md` |
| Domain vocabulary and decisions | `docs/agents/domain.md` → `GLOSSARY.md`, `CONTEXT.md`, `docs/adr/` |
| OpenCode production loop | `docs/agents/opencode-guide.md` |
| Versioning and releases | `docs/agents/versioning.md`, `docs/VERSIONS.md` |
| Architecture and data flow | `docs/architecture.md` |
| Authoring workflow and rules | `docs/authoring.md`, `docs/authoring-spec.md` |
| Design system and templates | `docs/design-system.md`, `templates/paper.typ` |
| Decisions and active plans | `docs/adr/`, `docs/plans/` |
| Diagram pipeline decision | `docs/diagram-engine-evaluation.md`, `docs/plans/2026-10-29-d2-pipeline-and-opencode-automation.md` |
