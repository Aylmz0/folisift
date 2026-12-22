// Folisift revision template. Guide content is generated from Markdown and
// must not inject raw Typst. This layout is for exam revision sheets and
// one-page knowledge organisers, not for long-form readers.

// ---- scale and palette --------------------------------------------------
#let body-size = __BODY_SIZE__
#let h1-size = __H1_SIZE__
#let h2-size = __H2_SIZE__
#let h3-size = __H3_SIZE__
#let lead-size = __LEAD_SIZE__
#let table-size = __TABLE_SIZE__
#let caption-size = __CAPTION_SIZE__
#let label-size = __LABEL_SIZE__
#let source-size = __SOURCE_SIZE__
#let code-size = __CODE_SIZE__
#let code-inline-size = __CODE_INLINE_SIZE__
#let toc-title-size = __TOC_TITLE_SIZE__
#let toc-sub-size = __TOC_SUB_SIZE__
#let toc-page-size = __TOC_PAGE_SIZE__
#let leading = __LEADING__
#let par-spacing = __PAR_SPACING__
#let list-spacing = __LIST_SPACING__

#let ink = rgb("#211E19")
#let muted = rgb("#5E574B")
#let soft = rgb("#6B6152")
#let faint = rgb("#75664E")
#let brick = rgb("#8A3E2F")
#let sage = rgb("#42594F")
#let gold = rgb("#B08A4F")
#let paper_bg = rgb("#FAF6EC")
#let linen = rgb("#D8CEBD")
#let cream = rgb("#F4ECDE")
#let sand = rgb("#F1EADB")
#let zebra = rgb("#F7F1E5")
#let headerfill = rgb("#EFE7D8")

// ---- shared helpers -----------------------------------------------------
#let tr_upper_str(text) = upper(text.replace("i", "İ").replace("ı", "I"))

#let tr_upper(body) = [
  #show "i": "İ"
  #show "ı": "I"
  #upper(body)
]

#let doc_lang = state("doc-lang", "tr")

#let ui_upper_str(text) = context {
  if doc_lang.get() == "tr" { tr_upper_str(text) } else { upper(text) }
}

#let ui_upper(body) = context {
  if doc_lang.get() == "tr" { tr_upper(body) } else { upper(body) }
}

#let source_ref(body) = box(text(
  font: "Inter",
  size: source-size,
  style: "normal",
  fill: faint,
  tracking: 0.02em,
)[[#body]])

#let fitted_image(path, alt: none, width: 90%, max_height: 14cm, fit: "contain") = layout(size => {
  let target = size.width * width
  let wide = image(path, width: target, alt: alt)
  // Scale the cap with the requested width so width=60% and width=90% are
  // visibly different even when both would hit the page-height guard.
  let cap = if fit == "width" { 1000cm } else { max_height * (width / 90%) }
  block(width: size.width)[
    #align(center, if fit != "height" and measure(wide).height <= cap {
      wide
    } else {
      image(path, height: cap, alt: alt)
    })
  ]
})

#let fig_label(number, word: "Şekil") = text(
  font: "Inter",
  size: label-size,
  tracking: 0.1em,
  fill: brick,
)[#upper(word + " " + number)]

#let toc_entry(level: 1, body: none, part: none, subs: true, key: "") = [
  #metadata((level: level, body: body, part: part, subs: subs, key: key)) <toc-entry>
]

#let sheet_title = state("sheet-title", "")

#let running_entry(text) = [
  #metadata((text: text)) <running-head>
]

#let running_header(left_text, right_text) = {
  set text(font: "Inter", size: 7.5pt, fill: rgb("#6F6454"), tracking: 0.12em)
  grid(
    columns: (1fr, auto),
    align(start)[#ui_upper_str(left_text)],
    align(end)[#text(tracking: 0.04em, fill: faint)[#right_text]],
  )
}

// ---- tables -------------------------------------------------------------
#let check_table_rows(size, columns, header: (), rows: (), group_rows: (), inset: 0pt) = {
  let header-height = if header.len() == 0 { 0pt } else {
    measure(width: size.width, table(columns: columns, inset: inset, ..header)).height
  }
  assert(
    header-height <= size.height,
    message: "E_TABLE_ROW_OVERFLOW: table header exceeds the printable page area",
  )
  let heights = rows.map(row => measure(
    width: size.width,
    table(columns: columns, inset: inset, ..row),
  ).height)
  for (index, height) in heights.enumerate() {
    assert(
      header-height + height <= size.height,
      message: "E_TABLE_ROW_OVERFLOW: table data row \(index + 1) plus any repeated header exceeds the printable page area",
    )
  }
  for group-row in group_rows {
    let pair-height = heights.at(group-row - 1) + heights.at(group-row)
    assert(
      header-height + pair-height <= size.height,
      message: "E_TABLE_ROW_OVERFLOW: table group row \(group-row) and its following data row exceed the printable page area",
    )
  }
}

#let table_block(caption: none, source: none, label: "Tablo", number: true, keep_with_next: false, allow_page_break: false, min_space_mm: none, body) = block(
  breakable: allow_page_break,
  sticky: keep_with_next,
  above: if min_space_mm == none { 3mm } else { min_space_mm * 1mm },
  below: 4mm,
)[
  #if caption != none [
    #context {
      let table_number = counter("table").get().first() + 1
      counter("table").step()
      block(above: 0pt, below: 1.5mm)[
        #if number [
          #text(font: "Inter", size: caption-size, weight: "semibold", fill: ink)[#label #table_number]
        ]
        #text(font: "Inter", size: caption-size, fill: ink)[ #caption]
      ]
    }
  ]
  #body
  #if source != none [
    #v(1mm)
    #text(font: "Inter", size: source-size, fill: faint)[#source]
  ]
]

#let data_table(columns: 1, header: (), rows: (), widths: none, allow_page_break: false, group_rows: ()) = {
  let cols = if widths == none or widths.len() == 0 { range(columns).map(_ => 1fr) } else { widths }
  let body = rows.flatten()
  let cells = if header.len() > 0 {
    (table.header(..header.map(cell => text(
      font: "Inter",
      size: table-size,
      weight: "semibold",
    )[#cell]), repeat: true), ..body)
  } else {
    body
  }
  let inset = (x: 1.5mm, y: 2mm)
  set text(size: table-size)
  set par(leading: 0.62em, spacing: 0pt, justify: false)
  layout(size => check_table_rows(
    size,
    cols,
    header: header,
    rows: rows,
    group_rows: group_rows,
    inset: inset,
  ))
  block(breakable: allow_page_break, above: 3mm, below: 4mm)[
    #table(
      columns: cols,
      stroke: (x, y) => if y == 0 {
        (top: 1pt + ink, bottom: 0.5pt + ink)
      } else if y == rows.len() {
        (bottom: 1pt + ink)
      } else {
        (bottom: 0.35pt + linen)
      },
      fill: (x, y) => if y == 0 {
        headerfill
      } else if calc.even(y) {
        zebra
      } else {
        none
      },
      inset: inset,
      ..cells,
    )
  ]
}

#let facts_table(rows, allow_page_break: false) = {
  set text(size: table-size)
  let inset = (left: 0pt, right: 3mm, top: 2mm, bottom: 2mm)
  layout(size => check_table_rows(
    size,
    (34mm, 1fr),
    rows: rows,
    inset: inset,
  ))
  block(breakable: allow_page_break, above: 4mm, below: 5mm)[
    #table(
      columns: (34mm, 1fr),
      stroke: (x, y) => if y < rows.len() { (top: 0.5pt + linen) } else { none },
      inset: inset,
      ..rows
        .map(row => (
          text(font: "Inter", size: label-size, tracking: 0.08em, fill: brick)[#ui_upper(row.at(0))],
          row.at(1),
        ))
        .flatten(),
    )
  ]
}

// ---- boxes --------------------------------------------------------------
#let labelled_box(
  label: none,
  fill: none,
  stroke: none,
  inset: (x: 3.2mm, y: 2.2mm),
  body,
) = block(
  fill: fill,
  stroke: stroke,
  inset: inset,
  width: 100%,
  above: 3mm,
  below: 3.2mm,
  breakable: false,
)[
  #set par(spacing: 1.4mm)
  #if label != none [
    #text(
      font: "Inter",
      size: label-size,
      weight: "semibold",
      tracking: 0.12em,
      fill: brick,
    )[#upper(label)]
    #v(1mm)
  ]
  #body
]

#let definition(label: none, body) = labelled_box(
  label: label,
  fill: cream,
  stroke: (left: 2pt + brick),
  inset: (left: 3.2mm, right: 3.2mm, top: 2.4mm, bottom: 2mm),
  body,
)

#let critical(label: none, body) = labelled_box(
  label: label,
  fill: rgb("#F1EEE4"),
  stroke: (left: 2pt + sage),
  inset: (left: 3.2mm, right: 3.2mm, top: 2.4mm, bottom: 2mm),
  body,
)

#let example(label: none, body) = labelled_box(
  label: label,
  fill: none,
  stroke: (top: 0.5pt + linen, bottom: 0.5pt + linen),
  inset: (x: 0pt, y: 2mm),
  body,
)

#let note(label: none, body) = block(
  above: 2.8mm,
  below: 3mm,
  stroke: (left: 1pt + gold),
  inset: (left: 3mm, right: 0pt, top: 1.2mm, bottom: 1.2mm),
  width: 100%,
  breakable: false,
)[
  #set text(fill: muted)
  #set par(spacing: 1.4mm)
  #if label != none [
    #text(
      font: "Inter",
      size: label-size,
      weight: "semibold",
      tracking: 0.12em,
      fill: brick,
    )[#upper(label)]
    #v(1mm)
  ]
  #body
]

#let recall(label: "HATIRLA", body) = definition(label: label, body)
#let explain(label: "AÇIKLA", body) = note(label: label, body)
#let review_plan(label: "TEKRAR PLANI", body) = definition(label: label, body)

// ---- revision components ------------------------------------------------
#let answer(label: "CEVAP", body) = block(
  above: 2mm,
  below: 3mm,
  stroke: (top: 0.5pt + linen),
  inset: (top: 1.4mm),
  width: 100%,
  breakable: false,
)[
  #text(font: "Inter", size: label-size, weight: "semibold", tracking: 0.1em, fill: sage)[#upper(label)]
  #v(0.8mm)
  #set text(size: table-size, fill: muted)
  #set par(spacing: 1mm)
  #body
]

#let must_know(body) = block(breakable: false, above: 2mm, below: 3mm)[
  #set text(size: table-size)
  #set par(leading: 0.62em, spacing: 0.8mm, justify: false)
  #show list.item: it => block(
    fill: cream,
    inset: (x: 2.4mm, y: 2mm),
    width: 100%,
    above: 1.2mm,
    below: 1.2mm,
  )[#it.body]
  #body
]

#let synthesis_page(title: "TEK SAYFA SENTEZ", badge: "SINAV TEKRARI", body) = {
  set text(size: body-size, fill: ink)
  set par(justify: false, leading: leading, spacing: par-spacing)
  block(
    width: 100%,
    breakable: false,
    stroke: 1pt + brick,
    inset: (x: 6mm, y: 5mm),
  )[
    #text(font: "Inter", size: 9pt, tracking: 0.18em, fill: brick)[#ui_upper_str(badge)]
    #v(1.4mm)
    #text(font: "Inter", size: h1-size, weight: "semibold", tracking: -0.01em)[#title]
    #v(2mm)
    #line(length: 100%, stroke: 0.5pt + linen)
    #v(2mm)
    #columns(2, gutter: 7mm)[#body]
  ]
}

#let organiser_page(title: "", source: none, badge: "BİLGİ ORGANİZATÖRÜ", body) = page(header: none)[
  #set text(size: body-size, fill: ink)
  #set par(justify: false, leading: leading, spacing: par-spacing)
  #text(font: "Inter", size: 8.5pt, tracking: 0.18em, fill: brick)[#ui_upper_str(badge)]
  #v(1mm)
  #text(font: "Inter", size: h1-size, weight: "semibold", tracking: -0.01em)[#title]
  #v(1.4mm)
  #if source != none [
    #text(font: "Inter", size: source-size, fill: faint)[#source]
    #v(1.4mm)
  ]
  #line(length: 100%, stroke: 1pt + brick)
  #v(2mm)
  #columns(2, gutter: 6mm)[#body]
]

// ---- front matter and TOC ----------------------------------------------
#let front(kicker: "", title: "", lead: none, body) = block(
  above: 0pt,
  below: 5mm,
)[
  #text(font: "Inter", size: 8.5pt, tracking: 0.2em, fill: brick)[#ui_upper_str(kicker)]
  #v(1.4mm)
  #text(font: "Inter", size: h1-size, weight: "semibold", tracking: -0.015em)[#title]
  #v(1.4mm)
  #line(length: 100%, stroke: 1pt + brick)
  #if lead != none [
    #v(2mm)
    #text(size: lead-size, fill: muted)[#lead]
    #v(2mm)
  ]
  #body
]

#let toc_row(body, page, dest, sub: false) = grid(
  columns: (1fr, 15mm),
  stroke: (bottom: 0.35pt + linen),
  inset: (y: __TOC_ROW_INSET__),
  align(left)[
    #link(dest)[
      #text(size: if sub { toc-sub-size } else { toc-title-size }, fill: if sub { muted } else { ink })[#body]
    ]
  ],
  align(right)[
    #link(dest)[
      #text(font: "Inter", size: toc-page-size, fill: if sub { faint } else { brick })[#page]
    ]
  ],
)

#let toc_part(body) = grid(
  columns: (1fr, 15mm),
  stroke: none,
  inset: (top: 3mm, bottom: 1.2mm),
  text(font: "Inter", size: label-size, tracking: 0.14em, fill: brick)[#ui_upper(body)],
  [],
)

#let toc_page(title: "", note: "", label: "İÇİNDEKİLER", subs: true, depth: 2, toc_include: (), toc_exclude: ()) = page(header: none)[
  #set text(size: body-size, fill: ink)
  #text(font: "Inter", size: 8.5pt, tracking: 0.2em, fill: brick)[#label]
  #v(1.4mm)
  #text(font: "Inter", size: h1-size, weight: "semibold")[#title]
  #v(1.2mm)
  #text(size: table-size, fill: muted)[#note]
  #v(5mm)
  #context {
    let entries = query(<toc-entry>)
    let state = entries.fold((none, false, ()), ((last, subs, out), entry) => {
      let value = entry.value
      let page-number = counter(page).at(entry.location()).first()
      let text = value.key
      let included = if toc_include.len() == 0 { true } else { toc_include.any(term => text.contains(term)) }
      let excluded = if toc_exclude.len() == 0 { false } else { toc_exclude.any(term => text.contains(term)) }
      if not included {
        if value.level == 1 { (value.part, value.subs, out) } else { (last, subs, out) }
      } else if excluded {
        if value.level == 1 { (value.part, value.subs, out) } else { (last, subs, out) }
      } else if value.level == 1 {
        let part-rows = if value.part != none and value.part != last {
          out + (toc_part(value.part),)
        } else {
          out
        }
        (
          value.part,
          value.subs,
          part-rows + (toc_row(value.body, page-number, entry.location()),),
        )
      } else if value.level == 2 and subs and depth >= 2 {
        (last, subs, out + (toc_row(value.body, page-number, entry.location(), sub: true),))
      } else {
        (last, subs, out)
      }
    })
    state.at(2).join()
  }
]

// ---- sections -----------------------------------------------------------
#let chapter(
  part: "",
  side: "",
  kicker: "",
  title: "",
  toc: none,
  lead: none,
  range: none,
  running: "",
  flow: false,
  compact: false,
  subs: true,
  keep_with_next: true,
  break_before: false,
  break_after: false,
  allow_split: false,
  full_page_opener: false,
) = {
  if not flow or break_before or full_page_opener {
    pagebreak(weak: not (break_before or full_page_opener))
  }
  running_entry(running)
  toc_entry(level: 1, body: if toc == none { title } else { toc }, part: part, subs: subs, key: repr(if toc == none { title } else { toc }))
  block(above: if flow { 5mm } else { 0pt }, below: 5mm)[
    #line(length: 100%, stroke: 1.2pt + brick)
    #v(2.4mm)
    #grid(
      columns: (1fr, auto),
      text(font: "Inter", size: 7.5pt, tracking: 0.08em, fill: rgb("#6F6454"))[#ui_upper_str(part)],
      align(right)[#text(font: "Inter", size: 7.5pt, tracking: 0.08em, fill: rgb("#6F6454"))[#ui_upper_str(side)]],
    )
    #v(1.8mm)
    #text(font: "Inter", size: 8.5pt, tracking: 0.18em, fill: brick)[#ui_upper_str(kicker)]
    #v(1.2mm)
    #show heading.where(level: 1): it => text(
      font: "Inter",
      size: h1-size,
      weight: "semibold",
      tracking: -0.02em,
      fill: ink,
      hyphenate: false,
    )[#it.body]
    #heading(level: 1, outlined: true, bookmarked: true)[#title]
    #if lead != none [
      #v(1.8mm)
      #block(width: 100%, text(size: lead-size, fill: muted)[#lead])
    ]
    #if range != none [
      #v(1.8mm)
      #text(font: "Inter", size: source-size, tracking: 0.04em, fill: soft)[#range]
    ]
  ]
  if break_after {
    pagebreak(weak: false)
  }
}

#let two_col(flow: false, keep_with_next: false, min_rows_before_break: 0, body) = block(
  breakable: flow,
  sticky: keep_with_next,
)[
  #set text(size: table-size)
  #set par(justify: false, leading: 0.66em, spacing: 2mm)
  #show block: set block(above: 2.8mm, below: 0pt)
  #show heading.where(level: 3): set block(above: 4.5mm, below: 5mm)
  #columns(2, gutter: 8mm)[#body]
]

// ---- document -----------------------------------------------------------
#let revision_sheet(
  title: "",
  subtitle: "",
  course: "",
  language: "tr",
  sources: (),
  running: "",
  pilot: none,
  deck: none,
  cover_kicker: none,
  cover_title: none,
  cover_motif: none,
  cover_notes: (),
  date: none,
  author: "Folisift",
  keywords: (),
  body,
) = {
  set document(title: title, author: author, keywords: keywords, date: date)
  sheet_title.update(running)
  doc_lang.update(language)
  set page(
    paper: "a4",
    margin: (top: __MARGIN_TOP__, bottom: __MARGIN_BOTTOM__, left: __MARGIN_SIDE__, right: __MARGIN_SIDE__),
    fill: paper_bg,
    header: context {
      let current = here().page()
      let heads = query(<running-head>).filter(head => head.location().page() <= current)
      let left = if heads.len() > 0 { heads.last().value.text } else { "" }
      pad(top: 5mm, running_header(left, sheet_title.get()))
    },
    footer: context {
      set text(font: "Inter", size: 8pt, weight: "medium", fill: faint)
      align(center)[
        #text[Folisift] #h(3mm)
        #if here().page() == 1 [
          #link("https://github.com/Aylmz0/folisift")[github.com/Aylmz0/folisift] #h(3mm)
        ]
        #counter(page).display("1")
      ]
    },
  )
  set text(font: "Inter", size: body-size, fill: ink, lang: language, hyphenate: false)
  set par(justify: false, leading: leading, spacing: par-spacing, linebreaks: "optimized")
  set list(
    marker: ([#text(fill: brick)[—]], [•]),
    indent: 5mm,
    spacing: list-spacing,
  )
  set raw(tab-size: 2, theme: none)
  show raw.where(block: true): it => block(
    fill: sand,
    stroke: (left: 1.4pt + gold),
    inset: (left: 2.6mm, right: 2.6mm, top: 1.8mm, bottom: 1.8mm),
    width: 100%,
    breakable: false,
  )[
    #set par(leading: 0.55em)
    #text(font: "Noto Sans Mono", size: code-size)[#it]
  ]
  show raw.where(block: false): it => box(
    fill: sand,
    inset: (x: 0.7mm),
    text(font: "Noto Sans Mono", size: code-inline-size)[#it],
  )
  set figure(gap: 2mm)
  show figure: it => block(above: 3mm, below: 3mm, it)
  show figure.caption: it => block(
    above: 1.2mm,
    stroke: (top: 0.35pt + linen),
    inset: (top: 1.2mm),
  )[
    #set text(size: caption-size, style: "italic", fill: muted)
    #if it.numbering != none [
      #it.supplement
      #context it.counter.display(it.numbering)
      #h(1.5mm)
    ]
    #it.body
  ]
  show heading.where(level: 2): it => {
    toc_entry(level: 2, body: it.body, key: repr(it.body))
    block(above: 4.5mm, below: 1.8mm, sticky: true)[
      #text(font: "Inter", size: h2-size, weight: "semibold", tracking: -0.005em, fill: ink, hyphenate: false)[#it.body]
      #v(1mm)
      #line(length: 100%, stroke: 0.5pt + linen)
    ]
  }
  show heading.where(level: 3): it => block(above: 3.4mm, below: 1.4mm, sticky: true)[
    #text(font: "Inter", size: h3-size, weight: "semibold", tracking: 0.06em, fill: sage)[#ui_upper(it.body)]
  ]
  body
}

#let organiser(
  title: "",
  subtitle: "",
  course: "",
  language: "tr",
  sources: (),
  running: "",
  pilot: none,
  deck: none,
  cover_kicker: none,
  cover_title: none,
  cover_motif: none,
  cover_notes: (),
  date: none,
  author: "Folisift",
  keywords: (),
  body,
) = {
  set document(title: title, author: author, keywords: keywords, date: date)
  sheet_title.update(running)
  doc_lang.update(language)
  set page(
    paper: "a4",
    margin: (top: __MARGIN_TOP__, bottom: __MARGIN_BOTTOM__, left: __MARGIN_SIDE__, right: __MARGIN_SIDE__),
    fill: paper_bg,
    header: none,
    footer: context {
      set text(font: "Inter", size: 8pt, weight: "medium", fill: faint)
      align(center)[
        #text[Folisift] #h(3mm)
        #if here().page() == 1 [
          #link("https://github.com/Aylmz0/folisift")[github.com/Aylmz0/folisift] #h(3mm)
        ]
        #counter(page).display("1")
      ]
    },
  )
  set text(font: "Inter", size: body-size, fill: ink, lang: language, hyphenate: false)
  set par(justify: false, leading: leading, spacing: par-spacing, linebreaks: "optimized")
  set list(
    marker: ([#text(fill: brick)[—]], [•]),
    indent: 4mm,
    spacing: list-spacing,
  )
  show heading.where(level: 2): it => block(above: 2.4mm, below: 1mm, sticky: true)[
    #text(font: "Inter", size: h3-size, weight: "semibold", tracking: 0.06em, fill: sage)[#ui_upper(it.body)]
  ]
  show heading.where(level: 3): it => block(above: 1.8mm, below: 0.8mm)[
    #text(font: "Inter", size: label-size, weight: "semibold", tracking: 0.06em, fill: brick)[#ui_upper(it.body)]
  ]
  body
}
