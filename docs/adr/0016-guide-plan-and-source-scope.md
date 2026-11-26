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
   the strict legacy behavior; `page-citations` rejects a guide with no page
   citation. A generated scope sentence is not evidence.
4. Structure policy is explicit: `a-g`, IMRAD/soap/literature/brief and IRAC
   place source headings in the guide; selective genres keep them `PlanOnly`
   and gate on source scope instead of course coverage.
5. TODO items are the sole TODO authority. Sources without usable headings get
   a visible intro TODO; plan-only source headings do not become guide sections.
6. Preparing an existing guide preserves host content and visual decisions
   byte-for-byte. A digest mismatch reports a stale plan; it is advisory and
   never silently rewrites the guide.

## Consequences

- A six-source guide can be audited against one stable snapshot without
  treating derived headings as source truth.
- Zero-citation declaration guides still fail the scope contract; no full
  coverage is claimed for declaration mode.
- Build may use a digest-matching plan for expected headings and TODO reports,
  while legacy guides without a plan keep existing behavior.
- Scope grammar and mode changes require frontmatter edits and a fresh plan.
