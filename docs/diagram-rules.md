# Diagram rules

- 0-3 diagrams per chapter; one idea per diagram.
- 1-24 nodes, max 40 edges, tree/decision depth max 8.
- Use flow for processes, concept for relationships, tree/decision for hierarchy, sequence for messages, class/erd for structural models.
- Layouts: tala, dagre, elk. Record the layout in the manifest.
- `aspect_ratio` is a direction hint when `direction` is absent.
- `label_lines` is the preferred multiline label; escaped `\n` also renders.
- `class_styles` + `node_meta.class` colour legal outcome branches; `grid` builds matrix containers; `vars` avoids repeated literals; local `imports` are under data/d2.
- Shapes are an offline allowlist: rectangle, square, page, parallelogram, document, cylinder, queue, package, step, callout, stored_data, person, c4-person, diamond, oval, circle, hexagon, cloud.
- Groups may nest via `parent` (max three levels); per-group `direction` requires TALA.
- `label_format` is `plain` (default), `markdown` or `math`; the block delimiter grows automatically when label content has pipe-prefixed lines. The sanitizer is the hard gate: no `foreignObject`, no external `href`/`src`, no remote icons.
- `spacing` accepts `pad`, plus Dagre knobs with `layout: "dagre"` and ELK knobs with `layout: "elk"`.
- `folisift diagram render-spec --spec <file.json> --out <out.svg>` renders one standalone spec without a guide bundle; it is CLI-only because it runs D2.
- Node/group `width`/`height` and spec-level `width`/`max_height`/`fit` are validated, not ignored.
- `allow_page_span` is rejected: there is no real multipage placement. Split
  the diagram instead; a warning cannot bypass the fit contract.
- `diagram fit` reports `suggested_width_percent` and effective font size
  without mutating the spec. Effective text must stay at or above 6.5 pt and
  inside the Markdown 50–100% width range; otherwise split the diagram.
- Labels escape `$` as `\$` before D2 generation. Restyle invalidates diagram
  manifests by theme digest and returns `diagram build --guide <slug> --all`;
  it never executes D2.
- Sketch rendering is opt-in and off by default for legal/medical guides.
- No decorative images, stock photos or AI illustrations.
- Every diagram needs a takeaway caption, an alt text and provenance.
- The host writes JSON only; D2, SVG and Typst are engine-owned.
- Builds read pre-generated SVG; the CLI `folisift diagram build` is the only D2 caller.
