use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use folisift_parse::{
    AuditConfig, LayoutAudit, LayoutViolationKind, ViolationSource, audit_pdf,
    audit_pdf_with_config, outline_anchors,
};

const WIDTH: usize = 595;
const HEIGHT: usize = 842;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/pdf")
        .join(name)
}

#[derive(Debug, Clone)]
struct StructSpec {
    page: usize,
    role: String,
    mcid: i32,
}

#[derive(Debug, Clone)]
struct OutlineSpec {
    title: String,
    page: usize,
    y: Option<f32>,
}

fn pdf_literal(value: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for byte in value.bytes() {
        match byte {
            b'(' | b')' | b'\\' => {
                out.push(b'\\');
                out.push(byte);
            }
            _ => out.push(byte),
        }
    }
    out.push(b')');
    out
}

fn pdf_stream(content: &[u8]) -> Vec<u8> {
    let mut out = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    out.extend_from_slice(content);
    out.extend_from_slice(b"\nendstream");
    out
}

fn add_object(objects: &mut Vec<Vec<u8>>, body: Vec<u8>) -> usize {
    objects.push(body);
    objects.len()
}

fn build_pdf(
    page_contents: Vec<Vec<u8>>,
    tagged: bool,
    structs: &[StructSpec],
    outlines: &[OutlineSpec],
    image: bool,
    glyph_cmap: bool,
) -> Vec<u8> {
    let mut objects = vec![Vec::new(), Vec::new()];
    let mut page_objects = Vec::new();
    let mut content_objects = Vec::new();
    for content in page_contents {
        page_objects.push(add_object(&mut objects, Vec::new()));
        content_objects.push(add_object(&mut objects, pdf_stream(&content)));
    }

    let cmap_object = glyph_cmap.then(|| {
        let cmap = b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n2 beginbfchar\n<00> <0000>\n<01> <FFFD>\nendbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend";
        add_object(&mut objects, pdf_stream(cmap))
    });
    let mut font = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica".to_vec();
    if let Some(cmap_object) = cmap_object {
        font.extend_from_slice(format!(" /ToUnicode {cmap_object} 0 R").as_bytes());
    }
    font.push(b'>');
    let font_object = add_object(&mut objects, font);

    let image_object = image.then(|| add_object(&mut objects, Vec::new()));
    if let Some(image_object) = image_object {
        let mut body =
            b"<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length 3 >>\nstream\n".to_vec();
        body.extend_from_slice(&[0xff, 0x00, 0x00]);
        body.extend_from_slice(b"\nendstream");
        objects[image_object - 1] = body;
    }

    let mut struct_objects = Vec::new();
    let parent_tree_object;
    let mut struct_tree_object = None;
    if tagged {
        let mut by_page: BTreeMap<usize, Vec<(i32, usize)>> = BTreeMap::new();
        for spec in structs {
            let object = add_object(
                &mut objects,
                format!(
                    "<< /Type /StructElem /S /{} /P STRUCT_TREE /Pg {} 0 R /K {} >>",
                    spec.role, page_objects[spec.page], spec.mcid
                )
                .into_bytes(),
            );
            struct_objects.push(object);
            by_page
                .entry(spec.page)
                .or_default()
                .push((spec.mcid, object));
        }
        struct_tree_object = Some(add_object(&mut objects, Vec::new()));
        parent_tree_object = Some(add_object(&mut objects, Vec::new()));
        let mut numbers = Vec::new();
        for (page, entries) in by_page {
            let max_mcid = entries.iter().map(|(mcid, _)| *mcid).max().unwrap_or(0);
            let mut refs = vec!["null".to_string(); max_mcid as usize + 1];
            for (mcid, object) in entries {
                refs[mcid as usize] = format!("{object} 0 R");
            }
            numbers.push(format!("{page} [{}]", refs.join(" ")));
        }
        objects[parent_tree_object.unwrap() - 1] =
            format!("<< /Nums [{}] >>", numbers.join(" ")).into_bytes();
        let root = struct_tree_object.unwrap();
        objects[root - 1] = format!(
            "<< /Type /StructTreeRoot /K [{}] /ParentTree {} 0 R >>",
            struct_objects
                .iter()
                .map(|object| format!("{object} 0 R"))
                .collect::<Vec<_>>()
                .join(" "),
            parent_tree_object.unwrap()
        )
        .into_bytes();
        for object in struct_objects {
            let body = String::from_utf8(objects[object - 1].clone())
                .unwrap()
                .replace("STRUCT_TREE", &format!("{root} 0 R"));
            objects[object - 1] = body.into_bytes();
        }
    }

    let outline_root = (!outlines.is_empty()).then(|| add_object(&mut objects, Vec::new()));
    let mut outline_objects = Vec::new();
    for spec in outlines {
        let mut destination = format!(
            " /Dest [{} 0 R /XYZ 0 {} null]",
            page_objects[spec.page],
            spec.y.unwrap_or(0.0)
        );
        if spec.y.is_none() {
            destination = format!(" /Dest [{} 0 R /Fit]", page_objects[spec.page]);
        }
        let mut body = b"<< /Title ".to_vec();
        body.extend_from_slice(&pdf_literal(&spec.title));
        body.extend_from_slice(format!(" /Parent OUTLINE_ROOT{destination} >>").as_bytes());
        outline_objects.push(add_object(&mut objects, body));
    }
    if let Some(root) = outline_root {
        objects[root - 1] = format!(
            "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
            outline_objects.first().copied().unwrap_or(root),
            outline_objects.last().copied().unwrap_or(root),
            outline_objects.len()
        )
        .into_bytes();
        for object in outline_objects {
            let body = String::from_utf8(objects[object - 1].clone())
                .unwrap()
                .replace("OUTLINE_ROOT", &format!("{root} 0 R"));
            objects[object - 1] = body.into_bytes();
        }
    }

    let mut catalog = b"<< /Type /Catalog /Pages 2 0 R".to_vec();
    if tagged {
        catalog.extend_from_slice(
            format!(
                " /MarkInfo << /Marked true >> /StructTreeRoot {} 0 R",
                struct_tree_object.unwrap()
            )
            .as_bytes(),
        );
    }
    if let Some(root) = outline_root {
        catalog
            .extend_from_slice(format!(" /Outlines {root} 0 R /PageMode /UseOutlines").as_bytes());
    }
    catalog.push(b'>');
    objects[0] = catalog;
    objects[1] = format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        page_objects
            .iter()
            .map(|object| format!("{object} 0 R"))
            .collect::<Vec<_>>()
            .join(" "),
        page_objects.len()
    )
    .into_bytes();

    for (index, page_object) in page_objects.into_iter().enumerate() {
        let mut resources = format!("<< /Font << /F1 {font_object} 0 R >>");
        if image {
            resources.push_str(&format!(
                " /XObject << /Im0 {} 0 R >>",
                image_object.unwrap()
            ));
        }
        resources.push_str(" >>");
        let mut page = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {WIDTH} {HEIGHT}] /Resources {resources} /Contents {} 0 R",
            content_objects[index]
        );
        if tagged {
            page.push_str(&format!(" /StructParents {index}"));
        }
        page.push_str(" >>");
        objects[page_object - 1] = page.into_bytes();
    }

    let mut out = b"%PDF-1.7\n%".to_vec();
    out.extend_from_slice(&[0xe2, 0xe3, 0xcf, 0xd3, b'\n']);
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn text(x: usize, y: usize, size: usize, value: &str) -> Vec<u8> {
    let mut out = format!("BT /F1 {size} Tf {x} {y} Td ").into_bytes();
    out.extend_from_slice(&pdf_literal(value));
    out.extend_from_slice(b" Tj ET");
    out
}

fn marked(role: &str, mcid: i32, content: &[u8]) -> Vec<u8> {
    let mut out = format!("/{role} <</MCID {mcid}>> BDC\n").into_bytes();
    out.extend_from_slice(content);
    out.extend_from_slice(b"\nEMC");
    out
}

fn artifact(content: &[u8]) -> Vec<u8> {
    let mut out = b"/Artifact BMC\n".to_vec();
    out.extend_from_slice(content);
    out.extend_from_slice(b"\nEMC");
    out
}

fn image_content(mcid: Option<i32>, x: usize, y: usize, width: usize, height: usize) -> Vec<u8> {
    let mut out = format!("q {width} 0 0 {height} {x} {y} cm /Im0 Do Q").into_bytes();
    if let Some(mcid) = mcid {
        out = marked("Figure", mcid, &out);
    }
    out
}

fn normal_page(tagged: bool, overflow: bool) -> Vec<u8> {
    let heading = text(72, 760, 20, "Chapter One");
    let body = if overflow {
        text(72, 35, 10, "Body text collides with the running footer")
    } else {
        text(
            72,
            700,
            10,
            "This body paragraph stays inside the configured frame and contains enough text for a full audit fixture.",
        )
    };
    let footer = text(72, 30, 7, "Folisift 1");
    let mut content = if tagged {
        artifact(&footer)
    } else {
        b"/Artifact BMC\n".to_vec()
    };
    if tagged {
        content.push(b'\n');
        content.extend(marked("H1", 0, &heading));
        content.push(b'\n');
        content.extend(marked("P", 1, &body));
    } else {
        content.extend_from_slice(&footer);
        content.extend_from_slice(b"\nEMC\n");
        content.extend_from_slice(&heading);
        content.push(b'\n');
        content.extend_from_slice(&body);
    }
    content
}

fn normal_structs() -> Vec<StructSpec> {
    vec![
        StructSpec {
            page: 0,
            role: "H1".to_string(),
            mcid: 0,
        },
        StructSpec {
            page: 0,
            role: "P".to_string(),
            mcid: 1,
        },
    ]
}

fn normal_outline() -> Vec<OutlineSpec> {
    vec![OutlineSpec {
        title: "Chapter One".to_string(),
        page: 0,
        y: Some(760.0),
    }]
}

fn write_fixture(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("fixture.pdf");
    fs::write(&path, bytes).expect("write fixture");
    (directory, path)
}

fn audit_bytes(bytes: &[u8], expected_pages: Option<usize>, config: AuditConfig) -> LayoutAudit {
    let (_directory, path) = write_fixture(bytes);
    audit_pdf_with_config(&path, expected_pages, config).expect("audit")
}

#[test]
fn committed_paper_baseline_passes_layout_and_bookmark_checks() {
    let pdf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/baselines/pd0-pd1.pdf");
    let audit = audit_pdf(&pdf, Some(23)).expect("audit");
    assert!(audit.passed, "{audit:#?}");
    assert_eq!(audit.pages, 23);
    assert!(audit.tagged);
    assert!(audit.bookmarks > 60);
    assert!(audit.orphan_heading_pages.is_empty());
    assert!(audit.bookmark_mismatches.is_empty());
    assert!(audit.content_box_pages.is_empty());
    assert!(audit.image_overflow_pages.is_empty());
    assert!(audit.min_font_size >= 6.0);
    assert!(audit.layout_violations.is_empty(), "{audit:#?}");
}

#[test]
fn seeded_orphan_heading_fails() {
    let audit = audit_pdf(&fixture("orphan-heading.pdf"), None).expect("audit");
    assert!(!audit.passed);
    assert_eq!(audit.orphan_heading_pages, vec![1], "{audit:#?}");
}

#[test]
fn seeded_content_box_overflow_fails() {
    let audit = audit_pdf(&fixture("box-overflow.pdf"), None).expect("audit");
    assert!(!audit.passed);
    assert_eq!(audit.content_box_pages, vec![1], "{audit:#?}");
}

#[test]
fn seeded_multipage_overflow_fails_on_second_page() {
    let audit = audit_pdf(&fixture("multipage-overflow.pdf"), None).expect("audit");
    assert!(!audit.passed);
    assert_eq!(audit.content_box_pages, vec![2], "{audit:#?}");
}

#[test]
fn seeded_image_overflow_fails() {
    let audit = audit_pdf(&fixture("image-overflow.pdf"), None).expect("audit");
    assert!(!audit.passed);
    assert_eq!(audit.image_pages, 1, "{audit:#?}");
    assert_eq!(audit.image_overflow_pages, vec![1], "{audit:#?}");
}

#[test]
fn seeded_bookmark_mismatch_fails() {
    let audit = audit_pdf(&fixture("bookmark-mismatch.pdf"), None).expect("audit");
    assert!(!audit.passed);
    assert_eq!(audit.bookmarks, 1, "{audit:#?}");
    assert_eq!(audit.bookmark_mismatches.len(), 1, "{audit:#?}");
    assert!(audit.bookmark_mismatches[0].contains("Wrong destination"));
}

#[test]
fn every_style_pack_declares_layout_and_artifact_bands() {
    let styles = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../styles");
    let mut packs = fs::read_dir(&styles)
        .expect("read styles")
        .map(|entry| entry.expect("style entry").path())
        .filter(|path| path.is_dir() && path.join("tokens.json").is_file())
        .collect::<Vec<_>>();
    packs.sort();
    assert!(packs.len() >= 10, "{packs:?}");
    for pack in packs {
        let path = pack.join("tokens.json");
        let tokens: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read tokens"))
                .expect("parse tokens");
        let layout = tokens.get("layout").expect("layout tokens");
        for key in [
            "margin_top_mm",
            "margin_bottom_mm",
            "margin_side_mm",
            "header_height_mm",
            "footer_height_mm",
        ] {
            let value = layout
                .get(key)
                .and_then(serde_json::Value::as_f64)
                .unwrap_or_else(|| panic!("{} missing {key}", path.display()));
            assert!(value > 0.0, "{} has invalid {key}", path.display());
        }
    }
}

#[test]
fn tagged_normal_footer_passes_the_full_audit() {
    let bytes = build_pdf(
        vec![normal_page(true, false)],
        true,
        &normal_structs(),
        &normal_outline(),
        false,
        false,
    );
    let config = AuditConfig::default().with_expected_h1(["Chapter One".to_string()]);
    let audit = audit_bytes(&bytes, Some(1), config);
    assert!(audit.passed, "{audit:#?}");
    assert!(audit.tagged);
    assert_eq!(audit.h1_bookmark_set_ok, Some(true));
    assert!(audit.footer_collision_pages.is_empty(), "{audit:#?}");
    assert!(audit.layout_violations.is_empty(), "{audit:#?}");
}

#[test]
fn tagged_footer_overflow_records_body_frame_and_footer_collision() {
    let bytes = build_pdf(
        vec![normal_page(true, true)],
        true,
        &normal_structs(),
        &normal_outline(),
        false,
        false,
    );
    let audit = audit_bytes(&bytes, Some(1), AuditConfig::default());
    assert_eq!(audit.footer_collision_pages, vec![1], "{audit:#?}");
    assert!(audit.content_box_pages.contains(&1), "{audit:#?}");
    assert!(audit.layout_violations.iter().any(|violation| {
        violation.kind == LayoutViolationKind::FooterCollision
            && violation.source == ViolationSource::Text
    }));
    assert!(audit.layout_violations.iter().any(|violation| {
        violation.kind == LayoutViolationKind::BodyFrame
            && violation.source == ViolationSource::Text
    }));
}

#[test]
fn tagged_body_frame_overflow_is_checked_in_all_four_directions() {
    for content in [
        text(10, 400, 10, "left overflow"),
        text(72, 820, 10, "top overflow"),
        text(530, 400, 10, "right overflow"),
        text(72, 10, 10, "bottom overflow"),
    ] {
        let bytes = build_pdf(
            vec![marked("P", 0, &content)],
            true,
            &[StructSpec {
                page: 0,
                role: "P".to_string(),
                mcid: 0,
            }],
            &[],
            false,
            false,
        );
        let audit = audit_bytes(&bytes, Some(1), AuditConfig::default());
        assert!(audit.content_box_pages.contains(&1), "{audit:#?}");
        assert!(audit.layout_violations.iter().any(|violation| {
            violation.kind == LayoutViolationKind::BodyFrame
                && violation.source == ViolationSource::Text
        }));
    }
}

#[test]
fn tagged_image_overflow_has_image_geometry() {
    let mut content = marked("H1", 0, &text(72, 760, 20, "Chapter One"));
    content.push(b'\n');
    content.extend(image_content(Some(1), 520, 650, 100, 100));
    let bytes = build_pdf(
        vec![content],
        true,
        &[
            StructSpec {
                page: 0,
                role: "H1".to_string(),
                mcid: 0,
            },
            StructSpec {
                page: 0,
                role: "Figure".to_string(),
                mcid: 1,
            },
        ],
        &normal_outline(),
        true,
        false,
    );
    let audit = audit_bytes(&bytes, Some(1), AuditConfig::default());
    assert_eq!(audit.image_pages, 1, "{audit:#?}");
    assert_eq!(audit.image_overflow_pages, vec![1], "{audit:#?}");
    assert!(audit.layout_violations.iter().any(|violation| {
        violation.kind == LayoutViolationKind::ImageOverflow
            && violation.source == ViolationSource::Image
            && violation.bbox.x > 500.0
    }));
}

#[test]
fn tagged_fixed_table_overflow_has_table_evidence() {
    let bytes = build_pdf(
        vec![marked(
            "Table",
            0,
            &text(520, 700, 10, "Fixed table overflow"),
        )],
        true,
        &[StructSpec {
            page: 0,
            role: "Table".to_string(),
            mcid: 0,
        }],
        &[],
        false,
        false,
    );
    let audit = audit_bytes(&bytes, Some(1), AuditConfig::default());
    assert_eq!(audit.table_overflow_pages, vec![1], "{audit:#?}");
    assert!(audit.layout_violations.iter().any(|violation| {
        violation.kind == LayoutViolationKind::TableOverflow
            && violation.source == ViolationSource::Table
    }));
}

#[test]
fn untagged_footer_fallback_detects_only_real_collisions() {
    for overflow in [false, true] {
        let bytes = build_pdf(
            vec![normal_page(false, overflow)],
            false,
            &[],
            &normal_outline(),
            false,
            false,
        );
        let audit = audit_bytes(&bytes, Some(1), AuditConfig::default());
        assert!(!audit.tagged);
        assert_eq!(
            audit.footer_collision_pages,
            if overflow { vec![1] } else { Vec::new() },
            "{audit:#?}"
        );
    }
}

#[test]
fn missing_glyph_fixture_retains_nul_and_replacement_details() {
    let bytes = build_pdf(
        vec![b"BT /F1 12 Tf 72 700 Td (before \\001 \\000 after) Tj ET".to_vec()],
        false,
        &[],
        &[],
        false,
        true,
    );
    let audit = audit_bytes(&bytes, Some(1), AuditConfig::default());
    assert_eq!(audit.missing_glyphs, 2, "{audit:#?}");
    assert_eq!(audit.missing_glyph_details.len(), 2, "{audit:#?}");
    assert!(
        audit
            .missing_glyph_details
            .iter()
            .any(|detail| detail.codepoint == 0 && detail.snippet.contains("U+0000"))
    );
    assert!(
        audit
            .missing_glyph_details
            .iter()
            .any(|detail| detail.codepoint == u32::from('\u{FFFD}')
                && detail.snippet.contains("U+FFFD"))
    );
    assert!(audit.missing_glyph_details.iter().all(|detail| {
        detail
            .font
            .as_deref()
            .is_some_and(|font| font.contains("Helvetica"))
    }));
    assert!(!audit.missing_glyph_details_truncated);
}

#[test]
fn missing_glyph_detail_limit_reports_truncation() {
    let bytes = build_pdf(
        vec![b"BT /F1 12 Tf 72 700 Td (before \\001 \\000 after) Tj ET".to_vec()],
        false,
        &[],
        &[],
        false,
        true,
    );
    let config = AuditConfig {
        missing_glyph_detail_limit: 1,
        ..AuditConfig::default()
    };
    let audit = audit_bytes(&bytes, Some(1), config);
    assert_eq!(audit.missing_glyphs, 2, "{audit:#?}");
    assert_eq!(audit.missing_glyph_details.len(), 1, "{audit:#?}");
    assert!(audit.missing_glyph_details_truncated);
}

#[test]
fn partial_h1_bookmark_loss_fails_even_when_other_bookmarks_exist() {
    let bytes = build_pdf(
        vec![normal_page(true, false)],
        true,
        &normal_structs(),
        &normal_outline(),
        false,
        false,
    );
    let config = AuditConfig::default()
        .with_expected_h1(["Chapter One".to_string(), "Missing Chapter".to_string()]);
    let audit = audit_bytes(&bytes, Some(1), config);
    assert_eq!(audit.bookmarks, 1, "{audit:#?}");
    assert_eq!(audit.h1_bookmark_set_ok, Some(false), "{audit:#?}");
    assert!(
        audit
            .bookmark_mismatches
            .iter()
            .any(|value| value.contains("Missing Chapter")),
        "{audit:#?}"
    );
}

#[test]
fn real_h1_anchor_stranded_at_page_bottom_is_a_split() {
    let mut content = marked("H1", 0, &text(72, 60, 20, "Stranded H1"));
    content.push(b'\n');
    content.extend(marked(
        "P",
        1,
        &text(
            72,
            300,
            10,
            "Body content above the stranded heading is not body content below it.",
        ),
    ));
    let bytes = build_pdf(
        vec![content],
        true,
        &[
            StructSpec {
                page: 0,
                role: "H1".to_string(),
                mcid: 0,
            },
            StructSpec {
                page: 0,
                role: "P".to_string(),
                mcid: 1,
            },
        ],
        &[OutlineSpec {
            title: "Stranded H1".to_string(),
            page: 0,
            y: Some(60.0),
        }],
        false,
        false,
    );
    let (_directory, path) = write_fixture(&bytes);
    let anchors = outline_anchors(&path).expect("outline anchors");
    assert_eq!(anchors.len(), 1);
    assert!(anchors[0].y.is_some_and(|y| y > 700.0), "{anchors:?}");
    let config = AuditConfig::default().with_expected_h1(["Stranded H1".to_string()]);
    let audit = audit_pdf_with_config(&path, Some(1), config).expect("audit");
    assert_eq!(audit.chapter_split_pages, vec![1], "{audit:#?}");
    assert_eq!(audit.orphan_heading_pages, vec![1], "{audit:#?}");
    assert_eq!(audit.h1_bookmark_set_ok, Some(true), "{audit:#?}");
}

#[test]
fn diagram_heavy_page_without_a_stranded_h1_is_not_split() {
    let mut content = marked("H1", 0, &text(72, 760, 20, "Chapter One"));
    content.push(b'\n');
    content.extend(marked(
        "P",
        1,
        &text(
            72,
            700,
            10,
            "A short introduction precedes a diagram on this visual page.",
        ),
    ));
    content.push(b'\n');
    content.extend(image_content(Some(2), 100, 400, 200, 200));
    let bytes = build_pdf(
        vec![content],
        true,
        &[
            StructSpec {
                page: 0,
                role: "H1".to_string(),
                mcid: 0,
            },
            StructSpec {
                page: 0,
                role: "P".to_string(),
                mcid: 1,
            },
            StructSpec {
                page: 0,
                role: "Figure".to_string(),
                mcid: 2,
            },
        ],
        &normal_outline(),
        true,
        false,
    );
    let audit = audit_bytes(&bytes, Some(1), AuditConfig::default());
    assert!(
        audit.page_roles.iter().any(|page| page.visual),
        "{audit:#?}"
    );
    assert!(audit.chapter_split_pages.is_empty(), "{audit:#?}");
    assert!(audit.underfilled_pages.is_empty(), "{audit:#?}");
}
