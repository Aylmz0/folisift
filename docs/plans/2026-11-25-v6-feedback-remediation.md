# V6 feedback remediation — detailed plan

- **Status:** Implemented — all 19 findings have code, tests and documented gates; remaining production staging and human release approvals are explicit maintainer gates, and unresolved pd4 font-program evidence is disclosed rather than claimed complete.
- **Date:** 2026-11-25
- **Review:** 2026-11-26
- **Baseline:** Folisift 0.24.0, build 271, MCP schema 19, 41 tools
- **Primary source:** [`FOLISIFT-GERI-BILDIRIM-v6.md`](../FOLISIFT-GERI-BILDIRIM-v6.md) — 24 PASS / 9 PARTIAL / 6 OPEN P0/P1
- **Governance:** `AGENTS.md`, `CONTEXT.md`, `docs/architecture.md`, ADR-0004/0010/0011/0013/0014/0015, `docs/agents/opencode-guide.md`, `docs/agents/versioning.md`
- **External evidence:** `/home/yilmaz/Documents/DersNot` is an immutable, read-only production snapshot. Automated acceptance uses synthetic fixtures and repository outputs. Production rebuilds run only in a separate writable staging copy.
- **Target releases:**

| Release | MCP schema | Tools | Scope |
|---|---:|---:|---|
| **0.25.0** | **20** | **42** | Output-quality minimum: guide plan, source scope, rendered-artifact audit, table pagination/groups, TOC links, font-code normalization, visual seed/provenance, concurrency-safe artifacts, D2 restyle status/fit, all-gates reporting. |
| **0.26.0** | **21** | **43** | Visual-source minimum: local OCR sidecar, `visual_read`, deterministic topic labels, section aliases. |
| **0.27.0** | **22** | **43** | Semantic-review minimum: citation-aware claims, advisory semantic support, `guide_plan` review action. |

- **Portable automated definition of done:** every portable A-V6 row is green and external-only rows report `EXTERNAL_SKIPPED` when `FOLISIFT_V6_WORKSPACE` is absent; `make feedback-v6`, `cargo test --workspace`, workspace clippy, OCR feature clippy/test and `cargo fmt --all -- --check` pass; `git ls-files 'sources/*.pdf'` is empty.
- **Full local acceptance:** `make acceptance` passes when repository sources, baselines and production guide fixtures are available. It is not a portable CI requirement.
- **Production definition of done:** both 36-page guides rebuild in a writable staging copy with the new gates, strict audit 0, valid TOC annotations, synchronized D2 theme and reviewed visual provenance; `doctor`, package smoke test and release-specific PDFium/D2/model/tessdata sidecar hashes pass.
- **Human release gate:** factual accuracy/source references, G/coverage audit, draft table cells, visual/pedagogical quality and release approval are signed off separately. Automated PASS is necessary, not sufficient.
- **Not claimed:** 10/10. No score is assigned by this plan.

---

## 0. Executive diagnosis

The v6 report exposes four missing contracts:

1. **Plan is not a first-class artifact.** `prepare_guide` writes a skeleton, but there is no durable `GuidePlan` owning source units, structure slots, scope, TODO work and review state.
2. **Rendered-output quality is only partially measured.** Audit misses body/footer collisions, unbreakable table overflow, TOC annotation validity and actionable glyph details. A failed checked build can commit the official PDF and return success.
3. **Local artifact workflows are incomplete.** OCR, visual review/seeding, concurrent writes and D2 theme invalidation still require host scripts or manual sequencing.
4. **Semantic review surfaces are too literal.** Topic labels are raw headings, section reads require internal IDs, claims confuse citations/list markers with content, and `guide_plan` cannot review source-page candidates.

The fix order is contract-first: define the plan, scope, gate, artifact and review schemas; then make CLI, MCP, renderer and audit use the same implementation.

### 0.1 What the report gets right — and what is stale

| Report claim | Independent result |
|---|---|
| `prepare_guide` produces only the first heading | **Stale literally.** Current code writes every canonical outline heading; the v5 probe has 38 `##` headings. MCP summary shaping can make the response look smaller: `crates/folisift-mcp/src/lib.rs:5353-5355`, `:5414-5428`. |
| `audit:null` means audit is missing | **Not a defect.** `config.audit:null` is normal default policy: `crates/folisift-core/src/config.rs:184-211`. Prepare does not render a PDF. |
| Current production PDFs are broken | **No.** Both are 36 pages and current strict audit reports 0 issues after host repair. The detectors and workflows are incomplete. |
| TOC links do not exist | **Partially stale.** `paper`/`revision` emit native links; `clean`/`notes`/`workbook`/`reference` do not. No product gate validates them. |
| D2 does not quote labels | **Partially stale.** Quotes, backslashes, newlines, `[]` and `{}` work. `$` is not escaped. |
| Visual candidates lost sources | **Final serialized manifest has all six sources.** The unlocked read-modify-write and fixed `.tmp` race remain. |
| Missing glyph/chapter split are current PDF defects | **No.** Current PDFs have `missing_glyphs:0` and `chapter_split_pages:[]`. Diagnostics and detector semantics remain incomplete. |

### 0.2 External evidence snapshot

- `programlama`: 6 sources, 568 pages, 31,476 words, 94 low-text pages.
- `sorucozum.pdf`: 11 pages, 0 words, all low-text; only English Tesseract is installed.
- Visual gate input: 143 candidate-gated pages, 94 low-text pages, expected union **164**.
- Visual candidate review load: **210** core/table candidates across 57 multi-candidate pages.
- Current `visual-audit.json`: 164 page entries — 101 `describe`, 48 `native_table`, 15 `redraw`; no candidate-level provenance.
- Raw layout blocks contain PUA. The same base font (`OpenSymbol`) has multiple embedded font programs with different code→glyph maps.
- Both production PDFs: 36 pages, strict audit 0, 75/78 bookmarks.
- `programlama` uses `notes`; 12 link annotations for 75 TOC entries. `notes` preview has 0 internal links; `paper` preview has valid links.
- Topics use `method:"model2vec"`, `label_source:"heading"` and include raw date/formula labels.
- Pinned D2 v0.9.0 confirms `$` needs `\$` escaping.

---

## 1. Verified findings and root causes

| ID | Pri | Verification | Root cause and evidence | Work package |
|---|---|---|---|---|
| F6-01 | P0 | **Partially stale; real gaps remain** | Skeleton writes outline headings, but has no `source_scope`/TODO contract, forces source chapters into A–G/selective output, does not map structured packs explicitly, and does not seed visual review: `outline.rs:366-475`, `mcp/lib.rs:2001-2051`, `coverage.rs:521-535`. | WP0.1 |
| F6-02 | P0 | **Valid** | Audit checks physical page bounds/horizontal body margins only; bottom-band text and body/footer image collisions are ignored: `audit.rs:361-375`, `:424-436`, `:488-490`. Inner tables remain unbreakable: `templates/notes.typ:118-153`; captionless tables lose `allow_page_break`: `markdown.rs:1487-1499`. | WP0.3 + WP0.4 |
| F6-03 | P0 | **Valid** | OCR exists only in `insights`; text/bbox/confidence is discarded and `pages_ocr` is requested-page count: `insights.rs:95-127`, `:137-173`, `:211-218`. MCP can enter LiteParse OCR/download paths. No `visual_read`. | WP2.1 |
| F6-04 | P1 | **Valid** | Six selective genres require `source_scope` and every page citation: `revision_coverage.rs:77-93`, `:130-171`; `gates.rs:16-26`. Declaration and page evidence are conflated. | WP0.1 |
| F6-05 | P1 | **Valid** | Expected visual pages exist only inside validation; no plan/seed/review surface: `visual_audit.rs:271-292`, `:559-580`. Page-level audit does not prove 210 candidate reviews. | WP1.1 + WP1.3 |
| F6-06 | P1 | **Valid** | Candidate and visual-audit writes use unlocked read-modify-write and fixed temp names: `visual_candidates.rs:149-188`, `visual_audit.rs:544-580`, MCP/CLI write paths. | WP1.1 + WP1.2 |
| F6-07 | P1 | **Valid** | Restyle writes config only; `diagram status` does not compare current theme: `cli/main.rs:1626-1674`, `mcp/lib.rs:1481-1534`, `diagram.rs:1906-1910`, `:2076-2127`. | WP1.4 |
| F6-08 | P1 | **Partially updated** | `d2_quote` misses `$`: `diagram.rs:1666-1677`. Fit ignores `max_height`/`fit`: `:420-463` vs `markdown.rs:590-629`. `allow_page_span` bypasses fit without multipage placement. | WP1.5 |
| F6-09 | P1 | **Valid** | Audit counts NUL/U+FFFD then drops page/font/snippet: `audit.rs:388-392`; no detail model: `:224-260`; MCP drops report on failure: `mcp/lib.rs:3584-3586`. | WP0.3 |
| F6-10 | P1 | **Valid** | Chapter role is inferred from char/font heuristics; split uses that role and one branch ignores visuals: `audit.rs:791-845`. Real H1 bookmarks already exist: `:91-118`. | WP0.3 |
| F6-11 | P2 | **Partially fixed** | `paper`/`revision` link TOC rows; `clean`/`notes`/`workbook`/`reference` do not. No annotation/destination gate. | WP0.5 |
| F6-12 | P2 | **Valid** | Text cleanup is whitespace-only; parser/cache/layout preserve PUA and old artifacts: `text.rs:19-28`, `parser.rs:95-102`, `source_cache.rs:43-74`, `layout.rs:115-149`. | WP0.6 |
| F6-13 | P2 | **Valid** | Model2Vec labels clusters with the first raw heading; lexical fallback lacks TF-IDF/cleanup/versioning: `topics.rs:94-115`, `:156-181`, `mcp/lib.rs:3219-3224`. | WP3.1 |
| F6-14 | P2 | **Valid** | Links read filters exact internal IDs only: `links/section.rs:46-55`, `cli/main.rs:1262-1277`, `mcp/lib.rs:961-970`. | WP3.2 |
| F6-15 | P2 | **Valid** | High-signal regex sees citation digits/list markers before cleanup; list scope is not inherited; verify uses substring overlap/fixed trimming: `claims.rs:23-28`, `:224-244`, `:291-316`, `mcp/lib.rs:5073-5153`. | WP3.3 |
| F6-16 | P2 | **Valid** | Generic tables are rectangular `Vec<Vec<String>>`; group rows exist only for glossary: `markdown.rs:953-970`, `:1311-1366`, `:1475-1485`. | WP0.4 |
| F6-17 | P3 | **Valid** | `guide_plan` is numeric lookup, not source-page review; alphanumeric IDs fail and sources are merged: `mcp/lib.rs:2954-3033`, `:5628-5641`. | WP3.4 |
| F6-18 | P3 | **Valid** | Standalone `:::` gets a generic error before pagebreak lookahead: `markdown.rs:212-245`. | WP1.6 |
| F6-19 | P3 | **Valid + extra correctness bug** | Gates return early: `build/lib.rs:160-416`. `layout.passed=false` can still commit official PDF and return `Ok`: `:418-458`; CLI lacks exit check: `cli/main.rs:1893-1940`. | WP0.2 |

**Build-order correction:** actual order is grammar → underfill → page budget → visual → coverage. The defects are early exit and false-success publication.

---

## 2. Normative contracts and design rationale

§3 is the normative work-package contract. §2 explains why. §6 is a derived acceptance summary and must not add a new pass condition.

### 2.1 `GuidePlan`: core DTO, parse builder, frontmatter authority

**Crate ownership**

- Serializable `GuidePlan` DTO lives in `folisift-core` (`crates/folisift-core/src/guide_plan.rs`).
- `folisift-parse::guide_plan` builds the DTO from inventory/layout evidence.
- CLI/MCP analyze first, then pass the DTO to scaffold/render orchestration.
- `folisift-build` consumes the DTO when present; legacy guides without a plan keep current frontmatter/structure/coverage behavior.
- `core::scaffold` remains the bundle/config primitive; it never depends on `folisift-parse`.

**Structure taxonomy**

| Structure ID | Skeleton policy | Coverage gate | Scope gate |
|---|---|---|---|
| `a-g` | A → source-ordered B → C–G | course | no |
| `imrad`, `soap`, `literature-matrix`, `executive-brief` | structure-pack sections; source headings map to plan slots | course | no |
| `irac` | case blocks + Issue/Rule/Application/Conclusion; no forced A–G/source chapter | course | no |
| `revision-sheet`, `knowledge-organiser`, `lecture-notes`, `workbook`, `formula-sheet`, `concept-summary` | required genre sections only; source headings are plan-only | source scope | yes |

**DTO shape**

```rust
pub struct GuidePlan {
    pub schema_version: u32,
    pub guide: String,
    pub structure: String,
    pub inventory_digest: String,
    pub content_digest: String,
    pub config_digest: String,
    pub source_scope: Option<String>,
    pub source_scope_mode: Option<SourceScopeMode>,
    pub sources: Vec<SourceUnit>,
    pub sections: Vec<PlanSection>,
    pub todos: Vec<TodoItem>, // sole TODO authority
}

pub struct SourceUnit {
    pub source: String, // portable source id, never an absolute path
    pub pages: PageRange,
    pub headings: Vec<PlannedHeading>,
}

pub struct PlanSection {
    pub id: String,
    pub title: String,
    pub level: u8,
    pub placement: SectionPlacement, // Guide | PlanOnly
    pub source: Option<String>,
    pub source_page_refs: Vec<PageRef>,
    pub required_by: Option<String>,
    pub todo_id: Option<String>,
}

pub struct PageRange { pub start: usize, pub end: usize }
pub struct PageRef { pub source: String, pub page: usize }
pub struct PlannedHeading {
    pub number: Option<String>,
    pub title: String,
    pub page: usize,
    pub level: u8,
    pub evidence: PlanHeadingEvidence,
    pub block_id: Option<String>,
    pub confidence: HeadingConfidence,
}
pub struct TodoItem {
    pub id: String,
    pub section_id: String,
    pub source: Option<String>,
    pub page: Option<usize>,
    pub reason: String,
}
pub enum SourceScopeMode { Declaration, PageCitations }
pub enum SectionPlacement { Guide, PlanOnly }
pub enum HeadingConfidence { High, Medium, Low }
pub enum PlanHeadingEvidence { Heading, Inline, TableCell, Layout, Toc }
```

**Lifecycle and build use**

1. Create bundle/config, analyze sources, build the plan, render skeleton, then write `data/guide-plan.json` with the generated content digest.
2. On existing guides, compute current content/config digests, preserve content and report plan staleness.
3. Build uses a digest-matching plan only for expected H1/TOC sets, A–G required-slot validation and TODO reporting. Scope/coverage remain frontmatter/inventory contracts. Stale or absent plans use legacy behavior and an advisory warning.

**Authority and staleness**

- `guide.md` frontmatter is authoritative for `source_scope` and `source_scope_mode`.
- `data/guide-plan.json` is a derived snapshot with stable inventory/content/config digests; it never silently overwrites frontmatter.
- Inventory digest excludes `generated_at` and includes source digests plus parser/normalization/plan-schema versions.
- A stale plan is advisory. Prepare on an existing guide preserves host content and reports staleness; it does not rewrite the guide.
- Sources with no usable headings get one `## Giriş`/localized intro TODO in A–G; selective genres keep the source unit plan-only.

**Heading policy**

- Numbered headings remain hierarchy anchors.
- Unnumbered explicit headings are level 3 when numbered anchors exist; when a source has no numbered anchors they become level 2.
- Reject author lines, chart labels, dates/formulas and hyphenated fragments with the shared title filter plus page/slide confidence.
- Deduplicate by `(source, number, page)` and `(source, normalized title, page)`.
- Keep evidence (`heading|inline|table_cell|layout|toc`) and block id; never invent a number.
- Confidence: `High` for explicit/inline/table-cell evidence, `Medium` for unnumbered explicit headings, `Low` for layout/TOC fallback.

**TODO contract**

```markdown
<!-- TODO: source=PD2 section=2.18 page=26 -->
```

- `count_body_chars` ignores HTML comments.
- TODO-only sections are empty for coverage and appear in `todo_sections`, not `weak_sections`.
- Remove invented `[source, s. 1]` citations from IRAC placeholders.
- Nested `###` content and `covers` markers attach to the correct `##` section.

**Visual bootstrap**

- If `visual-audit.json` is absent, write the current valid empty schema-1 manifest. WP1.1 migrates it to schema 2; no fake decisions are written.

**Acceptance**

- Six-source fixture: every `placement:Guide` section appears exactly once; plan-only source headings stay only in `data/guide-plan.json`.
- TR/EN skeleton tests cover every ID in `structures::packs()`.
- First checked build has no malformed scope/structure/manifest/grammar error. Content TODO, coverage, visual and dependent layout/page-budget gates may fail or be `blocked-by-content`.
- A fully populated synthetic plan fixture renders with strict audit 0.
- Repeated prepare preserves host `guide.md` and visual decisions byte-for-byte.

### 2.2 `source_scope`: declaration is not page-by-page proof

**Normative v1 grammar**

```yaml
source_scope: "pd1:1-87, pd2:1-97, sorucozum:1-11"
source_scope_mode: "declaration" # or "page-citations"
```

- Fields live only in frontmatter; guide config schema stays 3.
- Scope grammar: `SOURCE:START-END`, `SOURCE:PAGE`, `SOURCE:section:NUMBER`.
- Scope page lists are rejected in v1. Body citation lists such as `[PD2, s. 6, 19–20]` are supported.
- Overlapping scopes for the same source are rejected with a deterministic diagnostic; no silent merge.
- Automatic scope is a draft covering all configured sources' inventory pages. It becomes authoritative only when the host keeps it in frontmatter.
- The localized scope sentence is generated once in the scope section, contains no `[SOURCE, s. N]` citation token and is not citation evidence.

**Modes**

- `declaration` fails on malformed syntax, unknown source/section, out-of-range, overlap, out-of-scope body reference, or zero body citations for a source or rendered (`placement:Guide`) plan section. Uncited pages inside a valid scope are evidence, not failure.
- `page-citations` preserves strict every-page behavior.
- Missing mode remains `page-citations`; `guide_status` emits a migration hint. New prepare/scaffold output uses `declaration`.

**Reporting**

- `scope_declaration_passed` and `coverage_passed` are separate.
- Declaration mode never reports “full page coverage” or `GEÇTİ` for uncited pages.
- Explicit exclusions name source/page/reason and are not counted as covered.

This supersedes the selective-scope part of ADR-0004/authoring-spec and requires ADR-0016.

### 2.3 Build gates: typed reports, explicit transport and DAG

```rust
pub enum GateStatus { Pass, Fail, Blocked, NotRun }
pub enum Severity { Info, Warning, Error }

pub struct GateIssue {
    code: String,
    severity: Severity,
    page: Option<usize>,
    path: Option<String>,
    bbox: Option<folisift_parse::layout::Rect>,
    report_ref: Option<String>,
    message: String,
}

pub struct GateResult {
    name: String,
    status: GateStatus,
    blocked_by: Option<String>,
    reason: Option<String>,
    issues: Vec<GateIssue>,
    report_ref: Option<String>,
}

pub struct GateReport {
    passed: bool,
    draft_path: Option<String>,
    gates: Vec<GateResult>,
}

pub struct BuildFailure {
    message: String,
    draft_path: Option<String>,
    report: GateReport,
}
```

These types live in `folisift-build/src/gates.rs`. `folisift-core` receives mapped host diagnostics and never depends on `folisift-parse` geometry.

- Default remains fail-fast; later gates are `NotRun`.
- `build --check --all-gates` and MCP `build_guide all_gates:true` run independent gates once.
- `check:false + all_gates:true` is invalid.
- Failed checked builds never create/replace the official PDF. Existing official PDF remains unchanged; draft is kept.
- CLI prints GateReport JSON to stdout and exits 1.
- MCP returns `CallToolResult` with `isError:true`, bounded `structuredContent`, concise text summary and artifact path for full details.

**Dependency DAG**

| Gate | Depends on |
|---|---|
| grammar/structure | Markdown/config only |
| render/diagram | valid assets/specs |
| layout, underfill, page-budget, TOC | rendered PDF |
| visual | inventory + candidate/audit artifacts |
| coverage/scope | inventory + Markdown/frontmatter |

Missing prerequisites produce `Blocked`, never `Pass`. Content TODO may block release readiness even when layout diagnostics run.

### 2.4 Rendered-artifact audit: body frame, footer and glyph evidence

```rust
pub struct LayoutViolation {
    pub page: usize,
    pub kind: LayoutViolationKind, // BodyFrame, FooterCollision, TableOverflow, ImageOverflow
    pub bbox: Rect,                // PDF points, top-left origin
    pub text: Option<String>,
    pub source: ViolationSource,   // Text, Image, Table
}

pub struct MissingGlyphDetail {
    pub page: usize,
    pub codepoint: u32,
    pub font: Option<String>,
    pub snippet: String,
    pub bbox: Option<Rect>,       // null only with an explicit reason
    pub reason: Option<String>,
}
```

Rules:

1. Add explicit layout tokens to every style pack. One fallback authority is used by template and audit; no duplicate hard-coded margins.
2. Tagged PDFs: text `mcid` and page-object MCID separate body content from header/footer artifacts. Untagged fallback uses the configured footer band and known running/footer patterns.
3. Check body text and image bboxes in all four directions.
4. Record real body/footer intersections as `footer_collision_pages` and `layout_violations`; normal footer text alone is not a violation.
5. Keep `content_box_pages`/`overflow_pages`; add table detail when table/caption evidence exists.
6. Capture glyph page/codepoint/font/snippet/bbox before discarding; cap/group details and expose truncation.
7. Audit failure returns a bounded report plus artifact path; MCP does not reduce it to a string.

**Fixtures**

- Tagged Typst full-audit fixtures: footer overflow, body-frame overflow, fixed table, normal footer.
- Untagged synthetic fixtures test only the fallback detector; they are not expected to pass the tagging/bookmark gates.
- Missing-glyph fixtures cover NUL and U+FFFD, including `bbox:null + reason`.

### 2.5 Chapter split: real H1 anchors and complete bookmark set

- `PageRole::ChapterOpener` is never the split source of truth.
- Use level-1 PDF outline entries, destination page and Y as chapter anchors.
- Compare expected H1 set from guide/render plan with actual outline; partial bookmark loss is a failure, not only `bookmarks == 0`.
- Flag a split only when a real H1 anchor/title is stranded at page bottom without body content.
- Remove the “two consecutive inferred openers” rule.
- Diagram-heavy pages without a stranded real H1 do not flag.
- Visual pages are excluded from underfilled false positives independently of role.

### 2.6 TOC links: native annotations and an expectation set

- Port `paper/revision` linked `toc_row` to `clean`, `notes`, `workbook`, `reference`.
- `query(<toc-entry>)` remains the source; include/exclude/depth/subs rules determine eligible entries.
- Renderer/build produces `TocExpectation { entries, destinations }`.
- Audit verifies title and page-number annotations for every eligible entry. Standalone audit without expectation reports `toc_link_coverage:"partial"`.
- Extend the PDFium adapter for internal GoTo/named destinations (`FPDFLink_GetDest`, destination page/Y) or prove an existing wrapper before implementation. URI-only `Page::links` is insufficient.
- No PyMuPDF post-processing and no duplicate host annotations.

### 2.7 Source font codes: font-program-aware normalization

**Critical evidence:** base font name is insufficient. Example:

| Embedded font program | Source PUA | Glyph-outline result |
|---|---|---|
| `pd4` xref 6051, SHA256 prefix `b0df84b60e11` | `U+F06C` | exact OpenSymbol `lambda` → `λ` |
| `pd1` xref 2006, SHA256 prefix `36a4fc2ba707` | `U+F06C` | ambiguous `uniE437`/`uniE570`; no safe Unicode mapping |
| `pd4` xref 6036, `72d5284ea14c` | `U+F0DE` | exact `arrowdblright` → `⇒` |
| `pd3` xref 2598, `f0fdfa81bfbf` | `U+F0C8` | exact `union` → `∪` |
| `pd3` xref 2588, `435232d13c30` | `U+F044` | exact `Delta` → `Δ` |

**Contract**

1. Enable `extract_text_metadata:true` and normalize at the LiteParse adapter boundary before page/block text flattening, where `TextItem.char_codes` and font metadata are available. Extend the adapter with `font_program_hash` from embedded font bytes; if LiteParse cannot expose it, build a Folisift-side PDFium page/font-resource map. Base font name alone is never an identity.
2. Mapping key is `(embedded font program hash, character code)`, not `(base font name, PUA)`.
3. Preserve raw artifacts. Host-facing text uses a reviewed Unicode replacement or visible `[PUA U+F0AE; font-program=<hash>]`.
4. Unknown/ambiguous codes are never silently dropped.
5. Add `TEXT_NORMALIZATION_VERSION` to text cache, inventory and layout artifacts; old artifacts are stale and regenerated.
6. NFKC is a second pass only.
7. Guide lint allows `\t`, `\n`, `\r`; NUL and unwanted C0/C1 characters fail with `E_MARKDOWN_PUA`, line/column and codepoint.
8. Mapping corpus/version is reviewed before WP0.6 is called complete.

### 2.8 Grouped tables: typed rows with a normative grammar

```markdown
::: table groups="1=Statik diller;5=Dinamik diller"
| Dil | Yıl | Özellik |
|---|---:|---|
| Fortran | 1957 | kompilasyon |
...
:::
```

- `TableRow::{Cells, Group}` is the only row model.
- Indices are 1-based data rows, excluding header. Ranges are not supported in v1.
- `\;` and `\=` escape separators inside labels; unescaped separators delimit entries.
- Group rows emit one `table.cell(colspan: columns, fill: ...)`.
- A group row must be followed by at least one data row; otherwise validation fails.
- `kind="facts"` rejects groups in v1 and receives its own pagination/audit fixture.
- Reuse existing table primitive/tokens. A new tint/fill role requires ADR-0002/0012 update.
- Combine with row-aware pagination and repeated headers.

### 2.9 `pagebreak`: targeted diagnostic

Canonical form remains `::: pagebreak` on one line. A following `:::` produces:

```text
pagebreak does not take a closing directive; write ::: pagebreak on one line
```

Preserve `E_MARKDOWN`, line number and nested `columns`/`columnbreak` behavior. No blind stray-closer skipping.

### 2.10 Visual plan, schema-2 provenance and human review

**Expected-set precedence**

1. Valid candidate manifest → low-text ∪ core/table candidate pages.
2. Stale/absent manifest → layout figure/table pages.
3. Remove source-qualified intentional pages.
4. Apply `visual_gate`/`visual_min_score` policy separately from expected-set construction.

`intentional_pages` is `Vec<PageKey { source, page }>` with reason/reviewer/digest.

**Schema 2**

- Accept schema 1 on read; write schema 2.
- Page entries gain `origin`, `reviewed`, `reviewed_by`, `reviewed_at`, `source_digest`, `candidate_scope`.
- Add `candidate_reviews[]` with `candidate_id`, bbox, reconstruction, suggested decision, optional decision, reason, review provenance and optional asset/hash/quality evidence.
- Legacy schema-1 entries migrate to `origin:"legacy"`, `reviewed:false`, `review_status:"legacy-unverified"`. They are not silently grandfathered as human-reviewed.
- `missing_candidates` blocks under `required`; under `warn` it is advisory. Missing low-text pages and unresolved entries still block in every mode.

**Seed workflow**

```text
folisift visual audit --guide <slug> --action plan|seed|apply|review
MCP: `visual_audit { guide, action, items?, reviewer?, reviewed_at?, dry_run? }` (mixed read/write; `read_only_hint:false`)
```

- `plan`: read-only expected/candidate report.
- `seed`: writes `data/visual-audit.seed.json` draft; no official audit write.
- `apply`: validates and atomically merges complete draft entries into `visual-audit.json`; preserves human entries. Incomplete embed drafts remain pending and cannot become official entries.
- `review`: requires explicit `items:[{page_key,candidate_id?,decision,reason}]` plus reviewer identity/time. There is no bulk self-approval in v1.
- Seed suggestions:
  - low-text/text reconstruction → `describe` draft;
  - real table → `native_table` draft;
  - unique/exact chart → `native_table` when native table evidence exists; otherwise `suggested_decision:"embed_crop"` with no invented asset;
  - D2 schematic → `redraw` draft without invented asset.
- One page entry per expected page **plus** one candidate review per core/table candidate. The v6 fixture expects 164 page entries and 210 candidate reviews.
- Stale inventory/scorer/source digest blocks apply/review.

Human visual/pedagogical approval remains mandatory even after schema validation.

### 2.11 Shared artifact store and candidate manifests

**Transaction protocol**

- Guide-level interprocess lock for `visual-audit.json`; guide+source lock for candidate writes. Lock ordering is guide → source.
- Unique temp names, file fsync, atomic rename and parent-directory fsync.
- Corrupt canonical data is a hard failure; no silent reset.

**Candidate storage**

- Canonical file: `data/visual-candidates/<source-id>-<blake3(source-id)[..8]>.json`.
- Each file is a single-source `CandidateManifest` using the existing parser.
- `data/visual-candidates.json` is a derived index.
- Canonical directory wins. Legacy combined file is imported only when canonical directory is absent.
- Corrupt canonical file: hard-fail. Corrupt derived index: quarantine and explicit locked rebuild.
- `CandidateReport.source_pages` is the real page count, including zero-candidate sources.
- `visual_audit.rs`, `folisift-build`, CLI and MCP all read canonical files/index.

Candidate manifest schema stays 1; storage layout changes.

### 2.12 Restyle and D2: invalidate, never execute D2 in restyle

ADR-0010 remains authoritative:

- Shared restyle orchestration lives in `folisift-build/src/restyle.rs`; `folisift-core` only provides the atomic config-write primitive. This avoids a core→render dependency cycle because `DiagramTheme`/`theme_digest` remain in `folisift-render`.
- `diagram status` accepts current guide style and reports stale IDs.
- CLI restyle returns stale IDs and the exact separate command `folisift diagram build --guide <slug> --all`.
- MCP restyle returns the same plan and never executes D2.
- `--rebuild-diagrams` is removed from this plan. A one-command restyle+D2 would require explicitly superseding ADR-0010 and updating AGENTS/architecture/OpenCode/diagram rules.
- Old SVG is retained; logical invalidation is auditable.
- No-op restyle does no work.

### 2.13 D2 labels and fit: renderer-consistent geometry

- `d2_quote` escapes `$` as `\$`; existing quote/backslash/newline behavior stays.
- Golden tests cover `$`, `${name}`, `[]`, `{}`, quotes, backslash, newline and Turkish.
- Correct root cause: `fit_report` uses requested width and full content-box height but ignores `max_height`/`fit`; renderer defaults to `max_height=14cm`, `fit="contain"`.
- Separate formulas for `contain`, `width`, `height`.
- `diagram fit` reports `suggested_width_percent` and effective font size; build never silently mutates the spec.
- Effective font size must be **at least 6.5 pt**. Below that, return split guidance.
- Clamp suggestion to Markdown's 50–100% range; otherwise recommend split.
- `allow_page_span:true` is a structured error until real multipage placement exists. Existing specs receive a deprecation/migration report; warning bypass is not allowed.

### 2.14 OCR / `visual_read`: local sidecar, no MCP process/network

**CLI**

```bash
folisift visual read --guide <slug> --source <source> --pages 1-3 \
  --ocr --ocr-language tur --dpi 300
```

- Verify local Tesseract and `tur.traineddata` before rendering. Set `LiteParseConfig.tessdata_path` to the verified bundle directory and disable auto-download; missing data is a hard `OCR_UNAVAILABLE` with a network trap test.
- Release archive bundles verified `tessdata/tur.traineddata` with hash/license; `doctor` reports it. Tesseract executable remains an explicit local prerequisite.
- Sidecar path: `guides/<slug>/data/ocr/<safe-source-key>-<digest>.json`, resolved through workspace write sandbox.
- Raw OCR sidecar is local-only/gitignored. Only schema/engine/source digests and review metadata may be committed; raw OCR text is never committed by default.

**Sidecar schema 1**

```text
schema_version, source_id, source_digest (blake3), guide content digest
engine, engine_version, engine_binary_hash, language, tessdata_hash
dpi, psm, preprocessing_version, renderer_version, pdfium_version
pages[]: page, width, height, status, text, lines[], words[], confidence
bbox: PDF points, top-left origin, rotation normalized
pages_requested, pages_attempted, pages_ocr, pages_skipped, pages_failed
```

- `pages_ocr` counts successful pages only.
- Numbers, dates, units and legal text are always `manual_review:true`, regardless of confidence.
- OCR text is untrusted and never authoritative without human verification/source reference.

**MCP**

- `visual_read { guide, source, pages, max_tokens }` reads sidecar only and returns `available`, sidecar/engine metadata, bounded page text/bbox/confidence, real page counts, `truncated` and `manual_review` flags.
- Missing sidecar returns `available:false`, render paths and the exact CLI command.
- `source_insights` gains optional `guide`. With `ocr:true` it returns `OCR_UNAVAILABLE` plus the exact CLI command when `guide` is present, or an explicit `--guide <guide>` template when absent; it never calls LiteParse OCR/Tesseract/download.
- `source_brief.pages_ocr` summarizes an existing guide sidecar when present; otherwise it reports `0` with `ocr_available:false` and never triggers OCR.
- No image bytes in MCP response; text/bbox is bounded with explicit truncation.

**Acceptance**

1. CLI produces sidecar for three pages with no text layer.
2. MCP reads text+bbox+confidence and real page counts.
3. CER/WER uses a fixed generated fixture, ground truth and documented NFKC/Turkish-case/punctuation/whitespace normalization; target CER ≤5%, WER ≤15%.
4. Process/network traps cover both `visual_read` and `source_insights(ocr:true)`.

### 2.15 Topic labels: deterministic TF-IDF over headings

- Keep Model2Vec cluster membership.
- Corpus is all unique normalized headings in the inventory, global across clusters.
- Tokenization: NFKC, PUA cleanup, alphanumeric Turkish tokens, numbering/citation/date/formula removal.
- Versioned stopword list covers Turkish/English slide boilerplate.
- `tfidf = cluster_tf * (ln((1+N)/(1+df)) + 1)`; top 1–3 terms; alphabetical tie-break.
- Cluster numbering follows existing deterministic cluster order.
- Fallback is localized `Konu N` / `Topic N`.
- Add `label_source:"tfidf-heading-terms"` and `labeler_version`; invalidate old caches.

### 2.16 Section aliases: one resolver, explicit grammar

Resolution order:

1. exact section ID;
2. `SOURCE:HEADING`;
3. `SOURCE:section:NUMBER`;
4. normalized full heading;
5. source-qualified section number.

Merge sections only when normalized heading is equal and page ranges are contiguous/overlapping. Ambiguous repeats return `ambiguous:true` and candidates. Unknown queries return `not_found` plus top-5 deterministic candidates using token Jaccard + section-prefix bonus; no score-0 filler.

Response adds `resolved_section_ids`, `resolved_heading`, `ambiguous`, `candidates`.

### 2.17 Claims and citation support: lexical verdict, semantic advice

**Extraction state machine**

- Remove citations/list markers before high-signal classification.
- Attributed lead-in/item opens list citation scope.
- Direct citation overrides current item and becomes scope for following items.
- Heading/directive/new paragraph resets scope; blank lines and code fences do not accidentally break a valid list.
- Add `citation_origin` and `inherited_from_line`.
- Counts: `direct_referenced`, `inherited_referenced`, `unreferenced`.

**Verification decision**

| Signal | Rule |
|---|---|
| Normalization | NFKC, Turkish case-fold, Markdown/citation removal, stopwords, numeric/unit constraints |
| `lexical_recall` | `matched unique content terms / unique claim content terms`; deterministic set intersection |
| `lexical_support` | `lexical_recall >= 0.60` and at least two matched content terms |
| `numeric_conflict` | number/date/unit mismatch vetoes verification |
| `semantic_similarity` | advisory only; never sets `verified:true` |
| `verified` | `lexical_support && !numeric_conflict`; means lexical support on the cited page, not factual truth |
| Model absent | deterministic lexical result + `semantic:"unavailable"` |
| `uncited` | checked claims with no direct/inherited citation |
| `unverified` | checked claims with a citation but `verified:false`; disjoint from `uncited` |
| Counts | `missing = uncited + unverified`; `missing <= checked` |

Fixed head/tail line trimming is removed; only known headers/footers are filtered. Count field names stay compatible; numeric values intentionally change.

Using embeddings as an advisory signal requires superseding ADR-0013's “never alter claims” clause. Build gates and truth verdicts remain unchanged.

### 2.18 `guide_plan` review: source-aware candidates and persistence

- Extend existing `guide_plan` with `action:"plan"|"review"` (default `plan`); tool count stays 43. Mark it mixed read/write explicitly.
- CLI: `folisift guide-plan --guide <slug> --action plan|review`; review accepts an explicit selection file or `--heading` + `--candidate` + `--reason` + `--reviewer` + `--reviewed-at`.
- MCP `guide_plan` review accepts `reviewer` and `reviewed_at` (or a selection file containing them) and is marked mixed read/write.
- Evidence index: source sections/headings/page map, layout heading blocks, selected manifest rows and review artifact.
- Keys: `(source, section_id)` and `(source, normalized_title)`.
- Return **1–5** real candidates. If none, return `insufficient_evidence`; never invent pages. PD2 2.6 fixture must produce at least three.
- Add `source_page_refs`; never merge different sources into one range.
- Persist `data/guide-plan.review.json` schema 1 with `schema_version:1`, stable inventory/content/config digests, selected candidate, reason, reviewer and timestamp.
- Stale review is rejected. Review never modifies `guide.md` or coverage status.

---

## 3. Work packages

Each package has explicit dependencies, files, tests and completion criteria. Docs/ADRs for a contract land with that contract before its release.

### WP0.0 — V6 acceptance harness and contract inventory

**Findings:** all  
**Release:** 0.25.0  
**Depends on:** none  
**Files:** `scripts/check-feedback-v6.py` (new), `scripts/artifact-backup.sh` (new), `scripts/artifact-restore.sh` (new), `Makefile`, `scripts/acceptance.sh`, `.github/workflows/ci.yml`, MCP schema/tool-count tests.

**Changes**

1. Add portable fixtures for all A-V6 rows, including synthetic 94+143→164 visual plan and 210 candidate reviews.
2. Add `make feedback-v6`; call it from `make acceptance`.
3. Keep external production harness optional via `FOLISIFT_V6_WORKSPACE`; external-only rows return `EXTERNAL_SKIPPED` when absent, and destructive tests never run against the evidence snapshot.
5. Add backup/restore scripts with a hash manifest and a restore drill for every migrated artifact class.
6. Add exact release schema/tool/profile inventory tests. Place `visual_audit` in authoring/review/full and `visual_read` in source/review/full; keep each active profile at or below 15 tools and update capability `profile_sizes`.

**Completion:** `make feedback-v6` runs without external PDFs and reports each A-V6 ID; backup→restore→hash verification→doctor/build/audit succeeds on a disposable guide.

### WP0.1 — `GuidePlan`, structure taxonomy and source scope

**Findings:** F6-01, F6-04  
**Release:** 0.25.0  
**Depends on:** WP0.0  
**Files:** `crates/folisift-core/src/guide_plan.rs` (new), `crates/folisift-parse/src/guide_plan.rs` (new), `crates/folisift-parse/src/outline.rs`, `crates/folisift-parse/src/revision_coverage.rs`, `crates/folisift-core/src/gates.rs`, `crates/folisift-core/src/scaffold.rs`, `crates/folisift-build/src/lib.rs`, `crates/folisift-cli/src/main.rs`, `crates/folisift-mcp/src/lib.rs`, `docs/adr/0016-guide-plan-and-source-scope.md` (new), `CONTEXT.md`, `docs/architecture.md`, `docs/authoring.md`, `docs/authoring-spec.md`.

**Changes**

1. Add core DTO and parse builder with stable digests.
2. Implement the three structure policies in §2.1, including plan-guided A–G required-slot validation for new guides.
3. Add frontmatter-only scope grammar/modes and draft scope sentence.
4. Replace placeholder prose with TODO; fix body counting and nested covers.
5. Write empty visual schema-1 manifest when absent.
6. Preserve host content on repeated prepare; report stale plan.

**Tests:** every structure ID TR/EN; six-source plan; TODO-only coverage; declaration/page-citations; zero-citation failure; overlap/out-of-range; body citation lists; idempotent prepare.

**Acceptance:** A-V6-01, A-V6-04.

### WP0.2 — Gate collector and failed-build publication safety

**Findings:** F6-19 + false-success bug  
**Release:** 0.25.0  
**Depends on:** WP0.0  
**Files:** `crates/folisift-build/src/gates.rs` (new), `crates/folisift-build/src/lib.rs`, `crates/folisift-cli/src/main.rs`, `crates/folisift-mcp/src/lib.rs`, `crates/folisift-core/src/diagnostic.rs` (host mapping only).

**Changes**

1. Add typed GateReport/BuildFailure and DAG statuses.
2. Add `all_gates`; keep default fail-fast.
3. Never create/replace official PDF on failed checked build.
4. CLI JSON+exit 1; MCP bounded structured error.
5. Reject invalid option combinations.

**Tests:** multi-failure, render/stale-D2/inventory/manifest prerequisites, official PDF present/absent, default NotRun, invalid options, bounded MCP details.

**Acceptance:** A-V6-19.

### WP0.3 — Rendered-artifact audit, glyph details and chapter anchors

**Findings:** F6-02, F6-09, F6-10  
**Release:** 0.25.0  
**Depends on:** WP0.0  
**Files:** `crates/folisift-parse/src/audit.rs`, `crates/folisift-parse/tests/audit.rs`, `crates/folisift-mcp/src/lib.rs`, `crates/folisift-cli/src/main.rs`, style layout tokens.

**Changes**

1. Add BodyFrame/FooterCollision/ImageOverflow/TableOverflow diagnostics.
2. Add MCID/body-artifact separation and untagged fallback.
3. Add missing-glyph details and bounded report artifact.
4. Use expected H1 set + outline destination Y for split/bookmark validation.
5. Return structured MCP failure with bounded details.

**Tests:** tagged full-audit fixtures, untagged detector-only fixtures, glyph NUL/U+FFFD, partial bookmarks, diagram-heavy non-split, real stranded H1.

**Acceptance:** A-V6-02 (joint WP0.4), A-V6-09, A-V6-10.

### WP0.4 — Safe table pagination and grouped rows

**Findings:** F6-02, F6-16  
**Release:** 0.25.0  
**Depends on:** WP0.0; coordinated with WP0.3  
**Files:** `crates/folisift-render/src/markdown.rs`, `templates/*.typ`, `crates/folisift-parse/src/audit.rs`, render tests, ADR-0002/0012 if a new fill role is introduced.

**Changes**

1. Propagate `allow_page_break` to inner tables, including captionless/facts.
2. Add repeated-header row-aware pagination; reject oversized rows.
3. Add typed group rows and normative `groups` grammar.
4. Reject facts+groups in v1; require data row after group.

**Tests:** long table split, oversized row, group colspan/tint/escaping, invalid indices, facts pagination, existing baselines.

**Acceptance:** A-V6-02 (joint WP0.3), A-V6-16.

### WP0.5 — Native TOC links and annotation audit

**Finding:** F6-11  
**Release:** 0.25.0  
**Depends on:** WP0.0  
**Files:** `templates/clean.typ`, `templates/notes.typ`, `templates/workbook.typ`, `templates/reference.typ`, `crates/folisift-render/src/lib.rs`, `crates/folisift-parse/src/audit.rs`, PDFium adapter/internal-destination wrapper, PDF annotation tests.

**Changes**

1. Port linked TOC rows to all layouts.
2. Produce TocExpectation from rendered eligible entries.
3. Validate internal destination page/Y and printed page number.
4. Standalone audit reports partial coverage when expectation is unavailable.

**Tests:** A/B1–B3/F fixture in every layout, include/exclude/subs/depth, broken destination, rebuild idempotence.

**Acceptance:** A-V6-11.

### WP0.6a — Expose embedded font-program identity

**Finding:** F6-12 prerequisite  
**Release:** 0.25.0  
**Depends on:** WP0.0  
**Files:** `crates/folisift-parse/src/font_program.rs` (new), `crates/folisift-parse/src/parser.rs`, LiteParse adapter/dependency configuration, font-correlation tests.

**Changes**

1. Enable `extract_text_metadata:true` on the analysis path.
2. Correlate each `TextItem.char_codes` occurrence with its PDF font resource and embedded font bytes; expose a stable `font_program_hash`.
3. If LiteParse cannot expose the correlation, add a Folisift-side PDFium page/font-resource map. Base font name is not an acceptable fallback.
4. Record page, font resource, char code, hash and ToUnicode evidence for the mapping corpus.

**Completion:** every observed PUA occurrence in the v6 sources resolves to a stable font-program hash; ambiguous glyphs remain explicitly unresolved. A-V6-12 cannot start without this.

### WP0.6 — Font-program-aware source normalization

**Finding:** F6-12  
**Release:** 0.25.0  
**Depends on:** WP0.6a  
**Files:** `crates/folisift-parse/src/text_normalize.rs` (new), `crates/folisift-parse/src/font_program.rs`, `crates/folisift-parse/src/text.rs`, `parser.rs`, `source_cache.rs`, `layout.rs`, `inventory.rs`, `source_read.rs`, `crates/folisift-core/src/diagnostic.rs`.

**Changes**

1. Build reviewed `(font-program hash, char code)` mapping corpus from embedded glyph evidence; unresolved codes use visible markers.
2. Normalize before projection/block flattening; preserve raw artifacts.
3. Add normalization version to cache/inventory/layout; regenerate stale artifacts.
4. Add targeted PUA/control lint with allowed whitespace list.

**Tests:** verified mapping examples, same PUA/different font programs, ambiguous/unknown marker, old cache/inventory/layout invalidation, Turkish regression, guide lint.

**Acceptance:** A-V6-12.

### WP1.1 — Shared artifact transactions and visual-audit schema 2

**Findings:** F6-05, F6-06  
**Release:** 0.25.0  
**Depends on:** WP0.0  
**Files:** `crates/folisift-core/src/artifact_lock.rs` (new), `crates/folisift-parse/src/visual_audit.rs`, `crates/folisift-cli/src/main.rs`, `crates/folisift-mcp/src/lib.rs`, `docs/adr/0011-visual-audit-and-canonical-coverage.md`, `docs/adr/0015-source-visual-pipeline.md`.

**Changes**

1. Add guide/source lock protocol, unique temp/fsync/rename/parent fsync.
2. Add schema-2 provenance and candidate review model; accept schema 1.
3. Migrate legacy entries to `legacy-unverified`; no silent grandfathering.
4. Make `missing_candidates` block required gate.
5. Add migration report/backup.

**Tests:** schema-1 migration, legacy unresolved, provenance validation, concurrent decision writes, lock ordering, failed write leaves original intact.

**Acceptance:** A-V6-05 (joint WP1.3), A-V6-06 (joint WP1.2).

### WP1.2 — Canonical per-source candidate manifests

**Finding:** F6-06  
**Release:** 0.25.0  
**Depends on:** WP1.1  
**Files:** `crates/folisift-parse/src/visual_candidates.rs`, `crates/folisift-parse/src/visual_audit.rs`, `crates/folisift-build/src/lib.rs`, `crates/folisift-cli/src/main.rs`, `crates/folisift-mcp/src/lib.rs`.

**Changes**

1. Single-source CandidateManifest files with collision-safe names.
2. Derived index + legacy import/precedence.
3. Corrupt canonical hard-fail; corrupt index quarantine/rebuild.
4. Add real `source_pages`; update all readers/stale checks.

**Tests:** six concurrent MCP writes, multi-process same-source, zero-candidate page count, corrupt canonical/index, legacy fallback, build reads canonical index.

**Acceptance:** A-V6-06.

### WP1.3 — Visual plan, seed, apply and review

**Finding:** F6-05  
**Release:** 0.25.0  
**Depends on:** WP1.1, WP1.2  
**Files:** `crates/folisift-parse/src/visual_plan.rs` (new), `crates/folisift-parse/src/visual_audit.rs`, `crates/folisift-cli/src/main.rs`, `crates/folisift-mcp/src/lib.rs`, MCP profile/schema tests, `docs/adr/0015-source-visual-pipeline.md`, `docs/agents/opencode-guide.md`.

**Changes**

1. Shared expected-set precedence and source-qualified intentional pages.
2. Add `visual_audit` tool/CLI actions plan/seed/apply/review.
3. Generate page + candidate drafts; preserve human entries.
4. Require explicit review decision/reason/reviewer; stale apply/review fails.
5. No asset materialization or D2 execution in seed.

**Tests:** synthetic 164/210 fixture, idempotence, review gate, stale plan, concurrent seed+decision, CLI/MCP parity.

**Acceptance:** A-V6-05.

### WP1.4 — Restyle/theme-aware diagram status

**Finding:** F6-07  
**Release:** 0.25.0  
**Depends on:** WP0.0  
**Files:** `crates/folisift-build/src/restyle.rs` (new), `crates/folisift-core/src/config.rs` (atomic write primitive), `crates/folisift-cli/src/main.rs`, `crates/folisift-mcp/src/lib.rs`, `crates/folisift-render/src/diagram.rs`, `docs/adr/0010-d2-single-diagram-engine.md`, `docs/authoring.md`, `docs/agents/opencode-guide.md`.

**Changes**

1. Atomic shared restyle and theme digest.
2. Theme-aware diagram status.
3. Return stale IDs + separate `diagram build --all` command.
4. MCP never executes D2; no `--rebuild-diagrams`.

**Tests:** stale IDs, no-op, D2-missing plan, MCP trap, separate rebuild/theme hash, failed rebuild stays stale.

**Acceptance:** A-V6-07.

### WP1.5 — D2 escaping and renderer-consistent fit

**Finding:** F6-08  
**Release:** 0.25.0  
**Depends on:** WP0.0  
**Files:** `crates/folisift-render/src/diagram.rs`, `crates/folisift-render/src/markdown.rs`, `crates/folisift-cli/src/diagram_cmd.rs`, diagram rules/authoring docs.

**Changes**

1. Escape `$`.
2. Unify contain/width/height formulas; suggestion only.
3. Enforce ≥6.5 pt and 50–100% width range.
4. Reject `allow_page_span` until real multipage placement; migration report.

**Tests:** D2 golden labels, pinned D2 render, tall flow, width override, font floor, page-span rejection.

**Acceptance:** A-V6-08.

### WP1.6 — Targeted pagebreak diagnostic

**Finding:** F6-18  
**Release:** 0.25.0  
**Depends on:** none  
**Files:** `crates/folisift-render/src/markdown.rs`, render diagnostics tests/docs.

**Completion:** exact one-line syntax message; valid nested columns unchanged. A-V6-18.

### WP2.1 — Local OCR sidecar and `visual_read`

**Finding:** F6-03  
**Release:** 0.26.0  
**Depends on:** WP0.0, WP1.1 artifact sandbox conventions  
**Files:** `crates/folisift-parse/src/ocr.rs` (new), `crates/folisift-parse/src/insights.rs`, `crates/folisift-mcp/src/lib.rs`, `crates/folisift-cli/src/main.rs`, `scripts/package.sh`, `.gitignore`, ADR-0014, OpenCode guide.

**Changes**

1. CLI local OCR sidecar with verified Turkish tessdata and full schema.
2. MCP sidecar-only `visual_read`; `source_insights(ocr:true)` sidecar/unavailable.
3. Disable LiteParse runtime download/process path in MCP; set verified `tessdata_path` for CLI and fail closed on missing data.
4. Bundle verified `tur.traineddata`; doctor validates engine/data.
5. Human review for all critical values.

**Tests:** mock adapter, real Turkish fixture/CER/WER, bbox/rotation, page counts, safe path, missing data/network trap, MCP process/network traps; run `cargo test -p folisift-cli --features ocr-tesseract`.

**Acceptance:** A-V6-03.

### WP3.1 — Deterministic topic labels

**Finding:** F6-13  
**Release:** 0.26.0  
**Depends on:** WP0.6 normalization utility  
**Files:** `crates/folisift-links/src/topics.rs`, MCP cache, tests/docs.

**Changes:** global heading TF-IDF, versioned tokenizer/stopwords, localized fallback, labeler version/cache invalidation.

**Acceptance:** A-V6-13.

### WP3.2 — Shared section alias resolver

**Finding:** F6-14  
**Release:** 0.26.0  
**Depends on:** WP0.6 normalization utility  
**Files:** `crates/folisift-links/src/section.rs`, `crates/folisift-cli/src/main.rs`, `crates/folisift-mcp/src/lib.rs`, links tests.

**Changes:** grammar in §2.16, contiguous heading merge, ambiguity/not-found candidates.

**Acceptance:** A-V6-14.

### WP3.3 — Citation-aware claims and lexical support verdict

**Finding:** F6-15  
**Release:** 0.27.0  
**Depends on:** WP0.6 normalization utility  
**Files:** `crates/folisift-core/src/claims.rs`, `crates/folisift-mcp/src/lib.rs`, optional `folisift-links` embedder adapter, ADR-0013, tests/docs.

**Changes:** extraction state machine, count fields, lexical verdict, advisory semantic similarity, numeric veto.

**Acceptance:** A-V6-15.

### WP3.4 — Source-aware `guide_plan` review

**Finding:** F6-17  
**Release:** 0.27.0  
**Depends on:** WP0.1  
**Files:** `crates/folisift-parse/src/guide_plan.rs`, `crates/folisift-cli/src/main.rs`, `crates/folisift-mcp/src/lib.rs`, guide-plan tests/docs.

**Changes:** plan/review actions, 1–5 candidates, persisted schema-1 review, stable digests, source_page_refs.

**Acceptance:** A-V6-17.

---

## 4. Interface, artifact and versioning decisions

| Surface | Change | Compatibility |
|---|---|---|
| Guide config | schema 3 unchanged | Scope fields are frontmatter-only. |
| `source_scope` | mode + grammar + separate results | Missing mode stays strict; status emits migration hint. |
| `GuidePlan` | core DTO, schema 1 | Optional for legacy guides; derived snapshot only. |
| Build | typed GateReport/BuildFailure | Default fail-fast kept; official PDF protected. |
| Layout audit | BodyFrame/footer/glyph/TOC/chapter details | Additive; stricter release semantics. |
| Visual audit | schema 2 page + candidate provenance | Schema 1 read; legacy entries become unverified. |
| Candidate manifest | canonical per-source files + derived index | Schema 1 retained; legacy combined import. |
| OCR sidecar | schema 1, local-only | Separate from native cache; no MCP OCR process. |
| Links read | alias resolution | Exact-ID behavior preserved. |
| Claims | provenance + lexical/semantic signals | Field names kept; counts intentionally change. |
| `guide_plan` | `plan` / `review` action | Tool count unchanged; mixed read/write annotation. |
| MCP 0.25.0 | schema 20, 42 tools | Add `visual_audit`, `all_gates` field. |
| MCP 0.26.0 | schema 21, 43 tools | Add `visual_read`; links/topics additive. |
| MCP 0.27.0 | schema 22, 43 tools | Claims/guide-plan contract changes. |
| SemVer | 0.25/0.26/0.27 MINOR | New capabilities and stricter quality contracts. |

**Human review artifact**

`data/quality-review.json` schema 1 contains `schema_version:1`, `guide`, `content_hash`, `reviewed_at`, `reviewed_by`, `approvals:{factual_accuracy_source_refs,coverage_audit,tables,visuals}` and notes. It is a release gate, not a build gate.

**Mandatory ADRs/docs**

- ADR-0016: GuidePlan, structure taxonomy, scope modes and frontmatter authority.
- Update ADR-0004/0011: scope result separation, visual provenance, rendered-artifact gates.
- Update ADR-0015: candidate-level reviews, canonical candidate storage, seed workflow.
- Update ADR-0010: restyle invalidation only; D2 remains in `diagram build`.
- Update ADR-0013: semantic similarity advisory, never direct verification.
- Update ADR-0014: OCR sidecar, no runtime download, critical-value human review.
- Update `CONTEXT.md`, `docs/architecture.md`, `docs/authoring.md`, `docs/authoring-spec.md`, `docs/diagram-rules.md`, `docs/agents/opencode-guide.md`, `docs/design-system.md` when affected.

Each contract WP includes its ADR/docs before release. The final cross-release commit contains only release notes/version records.

---

## 5. Sequencing and commits

1. `test: add the portable v6 acceptance harness` — WP0.0.
2. `refactor(build): introduce typed gate reports` — WP0.2.
3. `fix(build): never publish a failed checked PDF` — WP0.2.
4. `feat(parse): add guide plans and source scope modes` — WP0.1 + ADR-0016/docs.
5. `feat(render): paginate and group tables safely` — WP0.4.
6. `fix(audit): detect body and footer collisions` — WP0.3.
7. `fix(audit): report glyph and chapter details` — WP0.3.
8. `fix(render): link every eligible TOC entry` — WP0.5.
9. `refactor(parse): expose embedded font program identity` — WP0.6a.
10. `fix(parse): normalize source font programs` — WP0.6.
11. `fix(visual): add artifact transactions and audit provenance` — WP1.1.
12. `fix(visual): store candidates per source` — WP1.2.
13. `feat(visual): plan, seed and review audit decisions` — WP1.3.
14. `fix(styles): invalidate diagrams on restyle` — WP1.4.
15. `fix(diagram): escape labels and unify fit geometry` — WP1.5.
16. `fix(render): diagnose pagebreak closing directives` — WP1.6.
17. `feat(ocr): add a local visual read sidecar` — WP2.1 + ADR-0014/docs.
18. `fix(links): generate deterministic topic labels` — WP3.1.
19. `fix(links): resolve section aliases` — WP3.2.
20. `fix(claims): inherit citations and separate support signals` — WP3.3 + ADR-0013/docs.
21. `feat(plan): add source page review` — WP3.4.
22. `docs: record cross-release v6 verification` — final acceptance summary only.

0.25.0 covers 1–16; 0.26.0 covers 17–19; 0.27.0 covers 20–22.
Each release includes its `docs/VERSIONS.md` row and release notes before tagging; commit 21 is only the cross-release verification summary.
F6-03 is P0 but explicitly scheduled for 0.26.0; 0.25.0 must not be described as the complete v6 fix. The maintainer owns tags, installer builds and remote pushes.

---

## 6. Acceptance matrix

| ID | Scope | Test | Pass condition | Evidence |
|---|---|---|---|---|
| A-V6-01 | Portable | Six-source greenfield plan | Every `placement:Guide` section appears once; plan-only headings stay in plan; declared structure shape correct; TODO-only empty; first build has no scope/structure/manifest/grammar error | MCP full response, files, GateReport |
| A-V6-02 | Portable + external | Table/body/footer audit | Deliberate overflow fails with page+bbox+kind; fixed tagged table passes; normal footer passes; untagged fixture tests fallback only | tagged/untagged fixtures + staged production PDF |
| A-V6-03 | Portable + external | Turkish OCR | CLI sidecar then MCP read returns text+bbox+confidence for 3 no-text-layer pages; real counts; CER/WER measured; no MCP process/network | sidecar + feature job |
| A-V6-04 | Portable + external | Source-scope modes | Declaration rejects zero citations/out-of-scope/overlap but allows uncited pages; page-citations stays strict; generated sentence is not evidence; missing mode hint | unit + staged 568-page guide |
| A-V6-05 | Portable + external | Visual seed/review | Synthetic plan has 164 pages + 210 candidate reviews; legacy becomes unverified; seed preserves humans/idempotent; explicit reviewed evidence passes | CLI/MCP reports + audit |
| A-V6-06 | Portable | Concurrent artifacts | Six concurrent candidate writes retain six sources; visual-audit writes do not lose updates; canonical/index corruption rules hold | multi-process harness |
| A-V6-07 | Portable + external | Restyle/D2 status | Restyle reports stale IDs; separate `diagram build --all` updates theme/SVG; build passes; MCP runs no D2 | manifests + trap executable |
| A-V6-08 | Portable | D2 labels/fit | `$` literal; fit uses max_height/fit; suggestion ≥6.5 pt or split; `allow_page_span` rejected | pinned D2 + Typst fixtures |
| A-V6-09 | Portable | Glyph details | page/codepoint/font/snippet returned; bbox or explicit null reason; count/truncation consistent; MCP keeps bounded report | glyph fixtures |
| A-V6-10 | Portable + external | Chapter/bookmarks | Diagram-heavy page without stranded H1 does not flag; real stranded H1 does; missing expected H1 fails; two real H1 chapters do not flag | audit fixtures |
| A-V6-11 | Portable + external | TOC links | Every eligible title+page annotation resolves to expected page; F included; include/exclude honored; no host post-process | PDF annotation tests |
| A-V6-12 | Portable + external | PUA normalization | Reviewed font-program mappings apply; ambiguous codes warn visibly; old cache/inventory/layout regenerate; guide PUA lint fails | raw font evidence + fixtures |
| A-V6-13 | Portable | Topic labels | No raw date/formula/PUA labels; deterministic TF-IDF; cluster membership unchanged; old cache rejected | topics fixtures |
| A-V6-14 | Portable | Section aliases | Heading/source:heading/source:section resolves split sections; exact ID preserved; ambiguity/not-found candidates | links fixtures |
| A-V6-15 | Portable | Claims/citations | Citation/list marker alone is not a claim; inheritance works; lexical verdict deterministic; semantic advisory never flips verified; numeric conflict vetoes | claims/verify fixtures |
| A-V6-16 | Portable | Grouped tables | Full-width tinted colspan groups; escaping valid; group without data row fails; long grouped table audits clean | render fixtures |
| A-V6-17 | Portable | Guide-plan review | 1–5 real source-aware candidates; PD2 fixture ≥3; selection persists; stale review rejected; no coverage change | PD2 2.6 fixture |
| A-V6-18 | Portable | Pagebreak diagnostic | Invalid closer gives exact one-line guidance; valid nested columns unchanged | Markdown tests |
| A-V6-19 | Portable | Gate/publish safety | Multi-failure report includes all independent gates; failed build creates/replaces no official PDF; CLI nonzero; MCP bounded structured failure | build fixtures |

**Human production gate:** `data/quality-review.json` approvals for accuracy/source refs, G audit, tables and visuals; maintainer release approval.

**Whole-plan gate:** all portable rows green; optional external harness green in staging; 43-tool MCP matrix has no new PARTIAL/FAIL; both production PDFs rebuild with new audit/TOC/table rules and human signoff.

---

## 7. Test strategy and CI ownership

1. **Portable unit/fixture tests** for every pure contract; no source PDFs required.
2. **Tagged Typst PDF fixtures** for full audit, overflow, TOC, bookmarks and tables.
3. **Untagged synthetic fixtures** only for fallback detector behavior.
4. **Synthetic visual fixture** reproducing 94 low-text + 143 candidate pages → 164 expected pages and 210 candidate reviews.
5. **OCR feature job** with generated Turkish scan, ground truth and documented CER/WER normalization.
6. **Concurrency tests** with threads and separate processes for candidates and visual audit.
7. **MCP integration** for new tools/actions, profiles, schema counts, bounded responses and process/network traps.
8. **External staging harness** only when `FOLISIFT_V6_WORKSPACE` points to a writable copy; never destructive against the evidence snapshot.
9. **Human review fixture** validates quality-review schema and release checklist.

**Portable CI/acceptance**

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p folisift-cli --all-targets --features ocr-tesseract -- -D warnings
cargo test --workspace
cargo test -p folisift-cli --features ocr-tesseract
make feedback-v6
git ls-files 'sources/*.pdf' # must print nothing
```

**Full local acceptance**

```bash
make acceptance # invokes make feedback-v6; external rows are skipped unless FOLISIFT_V6_WORKSPACE is set
```

`make feedback-v6` is portable by default. External production checks remain a separate maintainer gate in a writable staging copy.

---

## 8. Risks, migration and rollback

| Risk | Mitigation |
|---|---|
| Stricter body-frame audit breaks baselines | Explicit layout tokens, single fallback authority, release-candidate measurement, no threshold lowering. |
| Table pagination changes page counts/hashes | Intentional output change; rebuild staged guides/baselines; no unreadable shrink. |
| PUA map is wrong | Key by embedded font-program hash + char code; reviewed corpus; ambiguous marker; raw artifacts preserved. |
| Old inventory/layout survive normalization | Version fields + stale regeneration tests for all three artifact types. |
| Declaration weakens coverage | Separate scope/coverage results, zero-citation failure, explicit exclusions, no full-coverage claim, ADR-0016. |
| Visual schema-2 migration invalidates old guides | Migration report/backup; legacy-unverified state; explicit human review; no silent grandfathering. |
| Seed becomes gate laundering | Candidate-level provenance, reviewer identity/reason/digest, no self-approval, stale apply blocked. |
| Artifact writes lose updates | Shared guide/source locks, unique temp/fsync/rename/parent fsync, multi-process tests. |
| Restyle executes D2 outside allowed boundary | Restyle only invalidates/returns separate `diagram build` command; ADR-0010 unchanged. |
| OCR is inaccurate/non-deterministic | Opt-in, pinned engine/data hashes, confidence/bbox, CER/WER, human review for all critical values. |
| OCR sidecar leaks source-derived text | Local-only/gitignored raw sidecar, safe path/digest, metadata-only commit policy. |
| Topic labels degrade | Global TF-IDF, versioned tokenizer/stopwords, localized fallback, membership unchanged. |
| Citation inheritance leaks | Explicit reset rules, direct override, provenance line, state-machine tests. |
| Semantic similarity is mistaken for truth | Advisory field only; lexical verdict + numeric veto; ADR-0013 update. |
| D2 fit diverges from Typst | Shared geometry, suggestion-only, ≥6.5 pt, rendered fixtures. |
| `allow_page_span` becomes a bypass | Reject until real multipage placement; migration/deprecation report. |
| MCP grows too large | Exact schema/tool/profile counts per release; bounded responses. |

**Rollback inventory**

**Rollback procedure**

1. Stop guide writes and run `scripts/artifact-backup.sh --guide <slug> --out data/.v6-backup/<timestamp>`.
2. The backup manifest records relative path, byte size and SHA-256 for `guide.md`, `config.json`, visual audit/drafts, candidate canonical/index files, guide plan/review, OCR sidecars, source/layout/text caches, diagram specs/manifests/SVG and draft/official PDFs.
3. Restore with `scripts/artifact-restore.sh --guide <slug> --backup <path>` in this order: config/content → plan/review/visual/candidates/OCR → diagrams → caches → PDFs.
4. Verify every restored hash, run `folisift doctor`, regenerate stale caches, then run `build --check` and `audit --strict`.
5. If schema migration changed code, restore the previous release binary/tag before validating the old artifacts. `sources/` is never backed up or modified.

A Git revert alone is insufficient for persistent production artifacts; the restore drill is part of WP0.0 and every schema/storage migration WP.

---

## 9. Non-goals

- No 10/10 claim.
- No OCR default change; portable builds remain OCR-off.
- No network, shell or LLM call inside MCP.
- No D2 execution inside MCP, `folisift build` or `styles restyle`.
- No lowering audit thresholds or the 6.5 pt floor.
- No warning bypass for `allow_page_span`.
- No automatic approval of factual accuracy, G audit, table cells, visuals or release.
- No declaration-mode claim of full page coverage.
- No semantic-similarity-only `verified:true`.
- No host PDF post-processing for TOC, PUA, visual seed or D2 theme.
- No untagged fixture expected to pass full accessibility/bookmark gates.
- No committed source PDFs or copyrighted course content.

---

## 10. Reproduction and staging appendix

**Read-only product checks**

```bash
folisift audit --root /home/yilmaz/Documents/DersNot \
  --pdf output/programlama.pdf --guide programlama --strict
folisift audit --root /home/yilmaz/Documents/DersNot \
  --pdf output/veri-madenciligi.pdf --guide veri-madenciligi --strict
```

**Maintainer-only forensic checks** use a writable copy under
`/var/tmp/opencode/` and the v6 harness; direct D2/Python/PyMuPDF commands are not
part of the product or the OpenCode allowlist.

**D2 label regression** is a pinned integration fixture invoked through
`folisift diagram validate/build`; hosts never write D2/SVG directly.

**TOC baseline:** render the same A/B/F fixture with every layout and assert
eligible internal annotations. Baseline: paper/revision >0;
clean/notes/workbook/reference 0.

**Production staging:** copy the workspace, set `FOLISIFT_V6_WORKSPACE` to the
copy, run `make feedback-v6`, then record page counts, hashes, strict audit, TOC
links, D2 theme, visual provenance and human review. Never run corruption or
concurrency tests against the original snapshot.

---

## 11. Maintainer decisions

1. **Release split:** follow 0.25/0.26/0.27. Default: yes; 0.25 is not the complete v6 fix.
2. **Scope ADR:** approve ADR-0016 with frontmatter authority, declaration/page-citations split and zero-citation failure. Default: yes.
3. **Visual legacy migration:** schema-1 entries become `legacy-unverified` until reviewed. Default: yes; no silent grandfathering.
4. **OCR packaging:** bundle verified `tur.traineddata`; require local Tesseract executable. Default: yes.
5. **Audit layout tokens:** add explicit tokens to every pack with one fallback. Default: yes.
6. **Grouped tables:** use `groups="1=Label;5=Label"` with escaping, no ranges, facts rejected in v1. Default: yes.
7. **Semantic citations:** similarity is advisory only; lexical verdict remains authoritative. Default: yes.
8. **Diagram page span:** reject until real multipage placement. Default: yes.
9. **Restyle:** invalidate and return a separate `diagram build --all` command. Default: yes; no ADR-0010 supersede.
10. **Human review artifact:** `data/quality-review.json` schema 1 is required for release. Default: yes.
