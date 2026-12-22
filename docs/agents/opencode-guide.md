# OpenCode guide production runbook

This is the host-side loop for OpenCode. The MCP server is the hands; OpenCode
is the brain. The host may run shell commands listed here, but the MCP server
itself never runs a shell, D2 or a network request.

## Preconditions

- `libpdfium` is available to the binary (`folisift doctor`).
- D2 **v0.12.0** is available for `folisift diagram build`
  (`FOLISIFT_D2` or next to the binary).
- The workspace has `sources/*.pdf` and a writable `guides/`.

## Loop

```text
1. workspace_info
2. doctor
3. prepare_guide (analyze once, scaffold, outline)
4. read_source / search_source in 10–20 page chunks
5. visual candidates --write once per source; inspect the page and record
   every decision with visual_decision (never hand-edit visual-audit.json)
6. write guide.md with covers, audit and source refs
   (revision/organiser: declare source_scope and cite every scoped page)
7. for each meaningful mechanism or high-priority target:
     diagram validate → diagram save
8. shell: folisift diagram build --guide <slug> --all
9. diagram status
10. build_guide check=true
11. claims for the citation spot-check; cards for recall/answer export;
    links status/build when cross-document section links are needed
    graph build after analyze when a structural review graph is needed
12. folisift audit --pdf <output> --guide <slug> --expected-pages <n> --strict
13. make visual (when a baseline exists)
14. human review: accuracy, G audit, table drafts, visual quality
15. release only after approval
```

Do not skip the build/audit gates. Do not lower a threshold to make a run pass.

## Diagram rules

- Use a diagram for a process, hierarchy, relationship map or message flow.
  Choose `flow`, `concept`, `tree`, `sequence`, `class` or `erd` by the question.
- Do not use a diagram for a single fact, unrelated list or decoration.
- 0–3 diagrams per chapter; one idea per diagram.
- 1–12 nodes, max 20 edges, tree depth max 4; sequence 2–6 actors;
  class/ERD 1–6 types.
- Shapes come from the offline allowlist; `label_format` stays `plain` unless a
  short Markdown/math label is requested. Groups nest at most three levels.
- The host writes `diagrams/<id>.json`; it never writes D2, SVG or Typst.
- Every spec needs `title`, `caption`, `alt`, `source`.
- Reference the spec in `guide.md` as:

  ```markdown
  ::: diagram id="pipeline"
  :::
  ```

- After saving, run the returned CLI command. A build without the generated
  SVG is a hard error; there is no native fallback.

## Shell allowlist

Only these commands are needed in the production loop:

```bash
folisift diagram build --guide <slug> --id <id>
folisift diagram build --guide <slug> --all
folisift diagram status --guide <slug>
folisift diagram render-spec --spec <file.json> --out output/<name>.svg
folisift build --guide <slug> --check
folisift audit --pdf <output> --guide <slug> --expected-pages <n> --strict
make type-check
make visual
```

Do not call `d2`, `dot`, `python`, `node`, a browser or a network command
directly. The Folisift CLI owns D2 and its version check.

## Failure policy

| Failure | Action |
|---|---|
| D2 missing/version mismatch | stop; install/pin v0.12.0 or set `FOLISIFT_D2` |
| `diagram status` missing/stale | run the exact `diagram build` command |
| diagram too wide/tall | split the spec; do not shrink below 6.5 pt |
| coverage failure | fix the section; do not lower the threshold |
| visual audit missing | add one decision per low-text page; do not invent evidence |
| visual audit unresolved | fix the missing asset/reason; do not remove the page |
| underfilled page | reflow, move a compact chapter with `flow=true`, or justify it; no filler |
| visual diff | inspect the diff; update baseline only after review |
| source text ambiguous | inspect the page with `render_pages`; do not invent |
| table extraction draft | review against the source page before use |

Stop after two automatic retries on the same item and report the exact command
and error. Do not silently fall back to another diagram engine.

## Human gates

The following are never auto-approved:

- factual accuracy and source page references;
- the guide’s G/coverage-audit section;
- draft table cells;
- visual/pedagogical quality of figures;
- release tag and push.

These approvals are recorded in `data/quality-review.json` (schema 1). It
contains `guide`, `content_hash`, `reviewed_at`, `reviewed_by`, and
`approvals` for `factual_accuracy_source_refs`, `coverage_audit`, `tables` and
`visuals`. An automated PASS is necessary but not sufficient for release; the
file is a release gate, not a build gate. See `data/quality-review.example.json`.

## MCP surface

| Tool/resource | Use |
|---|---|
| `prepare_guide` | analyze sources, return visual targets and the visual-audit path |
| `build_guide` | render and enforce coverage + visual-audit gates |
| `claims` | write a high-signal claim/citation report for review |
| `cards` | export recall/answer pairs as Anki-compatible CSV |
| `read_blocks` | page-bounded view of stored layout blocks |
| `links` | status/build/read local semantic section links |
| `graph` | build/status/read the deterministic document graph |
| `check_coverage` | canonical coverage + visual-audit gate |
| `diagram` `validate` | validate a spec before saving |
| `diagram` `save` | write spec + generated D2 source |
| `diagram` `status` | check manifest/SVG freshness |
| `diagram` `render_plan` | get the exact CLI argv/command |
| `diagram` `list` | list specs and states |
| `folisift://diagram-schema` | JSON contract |
| `folisift://diagram-rules` | visual/caption rules |
| `write-diagram` prompt | short spec-writing prompt |
| `write-study-guide` prompt | full production prompt |
