# ADR-0016: Guide plans are derived; frontmatter owns source scope

- **Status:** Accepted
- **Date:** 2026-11-27
- **Deciders:** Maintainer

## Context

`prepare_guide` wrote a skeleton but left no durable record of source units,
structure slots, planned headings or TODO work. Selective genres also required
a source declaration to behave like page-by-page evidence, and the existing
coverage gate merged both meanings. The v6 feedback shows that this makes a
guide hard to audit and invites false coverage claims.

## Decision

1. `folisift-core` owns the serializable `GuidePlan` DTO (schema 1).
   `folisift-parse` builds it from inventory/layout evidence; core never
   depends on the parser. CLI and MCP write the derived snapshot to
   `data/guide-plan.json` after analysis.
2. `guide.md` frontmatter is authoritative for `source_scope` and
   `source_scope_mode`. The plan records the parsed values and stable
   inventory/content/config digests; it never silently overwrites frontmatter.
3. `declaration` and `page-citations` are separate modes. Missing mode keeps
   the strict legacy behavior; both modes reject malformed syntax, unknown
   sources/sections, out-of-range entries, overlapping scopes for one source,
   out-of-scope body references and zero citations for a scoped source. In
   `declaration`, uncited pages inside a valid scope are evidence but not
   failure; `page-citations` requires every scoped page. The two results are
   reported separately as `scope_declaration_passed` and `coverage_passed`, and
   declaration mode never claims full page coverage. A generated scope sentence
   is not evidence.
4. Structure policy is explicit: `a-g`, IMRAD/soap/literature/brief and IRAC
   place source headings in the guide; selective genres keep them `PlanOnly`
   and gate on source scope instead of course coverage.
5. TODO items are the sole TODO authority. Skeletons emit
   `<!-- TODO: source=... section=... page=... -->` markers instead of
   placeholder prose or invented `[SOURCE, s. 1]` citations. `page=0` means the
   page is not known yet. HTML comments (including TODO markers) never count as
   body characters; TODO-only sections are empty coverage rows and appear in
   `todo_sections`. Sources without usable headings get a visible intro TODO;
   plan-only source headings do not become guide sections.
6. Preparing an existing guide preserves host content and visual decisions
   byte-for-byte. First prepare writes `data/guide-plan.json` and, if absent, an
   empty valid `data/visual-audit.json`. A digest mismatch reports a stale plan;
   it is advisory and never silently rewrites the guide. Build uses only a
   digest-matching plan for expected H1/TOC/TODO/A–G slot reports; stale or
   absent plans retain legacy Markdown-derived behavior. A missing
   `source_scope_mode` is reported by `guide_status` as a migration hint.

## Consequences

- A six-source guide can be audited against one stable snapshot without
  treating derived headings as source truth.
- Zero-citation declaration guides still fail the scope contract; no full
  coverage is claimed for declaration mode.
- Build may use a digest-matching plan for expected headings and TODO reports,
  while legacy guides without a plan keep existing behavior.
- Scope grammar and mode changes require frontmatter edits and a fresh plan.
