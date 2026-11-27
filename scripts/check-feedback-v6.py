#!/usr/bin/env python3
"""Portable v6 acceptance harness.

Every row reports an explicit status. Rows that require the maintainer's
writable production staging copy are skipped unless FOLISIFT_V6_WORKSPACE is
set; they are never run against the immutable evidence snapshot.
"""

from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
BEHAVIORAL = {
    "A-V6-01": ("folisift-parse", "guide_plan::tests"),
    "A-V6-03": ("folisift-parse", "ocr::tests"),
    "A-V6-05": ("folisift-parse", "visual_plan::tests"),
    "A-V6-06": ("folisift-parse", "visual_candidates::tests"),
    "A-V6-07": ("folisift-build", "restyle::tests"),
    "A-V6-08": ("folisift-render", "diagram::tests"),
    "A-V6-09": ("folisift-parse", "audit::tests::missing_glyph"),
    "A-V6-13": ("folisift-links", "topics::tests"),
    "A-V6-14": ("folisift-links", "section::tests"),
    "A-V6-15": ("folisift-mcp", "citation"),
    "A-V6-16": ("folisift-render", "table"),
    "A-V6-17": ("folisift-parse", "guide_plan::tests"),
    "A-V6-18": ("folisift-render", "markdown::tests::rejects_stray_closing_directive"),
    "A-V6-19": ("folisift-build", "gates::tests"),
}

PORTABLE = {
    "A-V6-01": "guide plan and source scope contracts",
    "A-V6-03": "local OCR sidecar contract",
    "A-V6-06": "concurrent canonical artifacts",
    "A-V6-07": "restyle invalidation",
    "A-V6-08": "D2 escaping and fit",
    "A-V6-09": "missing glyph details",
    "A-V6-13": "deterministic topic labels",
    "A-V6-14": "section aliases",
    "A-V6-15": "claims and lexical support",
    "A-V6-16": "grouped tables",
    "A-V6-17": "guide plan review",
    "A-V6-18": "pagebreak diagnostic",
    "A-V6-19": "gate and publication safety",
}
EXTERNAL = {
    "A-V6-02": "rendered artifact audit on staged production PDF",
    "A-V6-04": "source scope on staged 568-page guide",
    "A-V6-05": "visual seed/review expected set",
    "A-V6-10": "chapter bookmarks on staged production PDF",
    "A-V6-11": "TOC annotations on every layout",
    "A-V6-12": "font-program PUA normalization",
}


def read(relative: str) -> str:
    path = ROOT / relative
    return path.read_text(encoding="utf-8") if path.is_file() else ""


def has(relative: str, *needles: str) -> bool:
    text = read(relative)
    return all(needle in text for needle in needles)


def run(cmd: list[str]) -> tuple[bool, str]:
    try:
        result = subprocess.run(
            cmd, cwd=ROOT, capture_output=True, text=True, timeout=1800
        )
    except (OSError, subprocess.SubprocessError) as error:
        return False, str(error)
    if result.returncode == 0:
        return True, "pass"
    lines = (result.stdout + result.stderr).strip().splitlines()
    return False, lines[-1] if lines else f"exit {result.returncode}"


def run_test(crate: str, filter: str) -> tuple[bool, str]:
    try:
        result = subprocess.run(
            ["cargo", "test", "-p", crate, filter],
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=1800,
        )
    except (OSError, subprocess.SubprocessError) as error:
        return False, str(error)
    if result.returncode != 0:
        lines = (result.stdout + result.stderr).strip().splitlines()
        return False, lines[-1] if lines else f"exit {result.returncode}"
    count = 0
    for line in result.stdout.splitlines():
        if line.startswith("running "):
            count = int(line.split()[1])
            break
    if count == 0:
        return False, "test filter matched no tests"
    return True, f"{count} test(s)"


def checks() -> dict[str, tuple[str, str]]:
    rows: dict[str, tuple[str, str]] = {}
    rows["A-V6-01"] = probe(
        has("crates/folisift-core/src/guide_plan.rs", "GuidePlan", "schema_version")
        and has("crates/folisift-parse/src/guide_plan.rs", "SourceScopeMode")
    )
    rows["A-V6-03"] = probe(
        has(
            "crates/folisift-parse/src/ocr.rs",
            "build_ocr_sidecar",
            "tessdata_path",
            "no runtime download",
        )
        and has("crates/folisift-mcp/src/lib.rs", "visual_read", "OCR_SIDECAR_UNAVAILABLE")
    )
    rows["A-V6-06"] = probe(
        has("crates/folisift-core/src/artifact_lock.rs", "lock", "fsync")
        and has("crates/folisift-parse/src/visual_candidates.rs", "write_source")
    )
    rows["A-V6-07"] = probe(
        has("crates/folisift-build/src/restyle.rs", "theme_digest", "diagram build")
        and "rebuild-diagrams" not in read("crates/folisift-cli/src/main.rs")
    )
    rows["A-V6-08"] = probe(
        has("crates/folisift-render/src/diagram.rs", "\\$", "suggested_width_percent")
        and has("crates/folisift-render/src/diagram.rs", "E_DIAGRAM_PAGE_SPAN")
    )
    rows["A-V6-09"] = probe(
        has(
            "crates/folisift-parse/src/audit.rs",
            "missing_glyph_details",
            "footer_collision_pages",
        )
    )
    rows["A-V6-13"] = probe(
        has(
            "crates/folisift-links/src/topics.rs",
            "TOPIC_LABELER_VERSION",
            "tfidf-heading-terms",
        )
    )
    rows["A-V6-14"] = probe(
        has(
            "crates/folisift-links/src/section.rs",
            "read_section_alias",
            "SectionResolver",
        )
    )
    rows["A-V6-15"] = probe(
        has("crates/folisift-mcp/src/lib.rs", "lexical_recall", "numeric_conflict")
        and has("crates/folisift-core/src/claims.rs", "citation_origin")
    )
    rows["A-V6-16"] = probe(
        has("crates/folisift-render/src/markdown.rs", "groups")
        and has("crates/folisift-render/src/markdown.rs", "allow_page_break")
    )
    rows["A-V6-17"] = probe(
        has("crates/folisift-mcp/src/lib.rs", "guide_plan", "reviewed_at")
        and has("crates/folisift-cli/src/main.rs", "GuidePlan", "reviewed_at")
    )
    rows["A-V6-18"] = probe(
        has(
            "crates/folisift-render/src/markdown.rs",
            "pagebreak does not take a closing directive",
        )
    )
    rows["A-V6-19"] = probe(
        has("crates/folisift-build/src/gates.rs", "GateReport", "Blocked", "NotRun")
        and has("crates/folisift-build/src/lib.rs", "all_gates")
    )
    return rows


def probe(ok: bool) -> tuple[str, str]:
    return ("PASS" if ok else "FAIL", "contract source" if ok else "missing contract marker")


def cargo_checks() -> list[dict[str, str]]:
    commands = [
        ("cargo-test", ["cargo", "test", "--workspace"]),
        ("cargo-clippy", ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]),
        (
            "cargo-clippy-ocr",
            [
                "cargo",
                "clippy",
                "-p",
                "folisift-cli",
                "--all-targets",
                "--features",
                "ocr-tesseract",
                "--",
                "-D",
                "warnings",
            ],
        ),
        ("cargo-fmt", ["cargo", "fmt", "--all", "--", "--check"]),
    ]
    return [
        {"check": name, "status": "PASS" if ok else "FAIL", "detail": detail}
        for name, (ok, detail) in ((name, run(cmd)) for name, cmd in commands)
    ]


def main() -> int:
    staging = os.environ.get("FOLISIFT_V6_WORKSPACE")
    rows = []
    for identifier, description in PORTABLE.items():
        status, detail = checks()[identifier]
        rows.append(
            {
                "id": identifier,
                "description": description,
                "scope": "portable",
                "status": status,
                "detail": detail,
            }
        )
    for identifier, description in EXTERNAL.items():
        rows.append(
            {
                "id": identifier,
                "description": description,
                "scope": "external",
                "status": "SKIPPED" if not staging else "MANUAL",
                "detail": "FOLISIFT_V6_WORKSPACE is not set" if not staging else "maintainer staging gate",
            }
        )
    for row in rows:
        if row["id"] in BEHAVIORAL:
            crate, test_filter = BEHAVIORAL[row["id"]]
            ok, detail = run_test(crate, test_filter)
            row["behavioral"] = {
                "command": f"cargo test -p {crate} {test_filter}",
                "status": "PASS" if ok else "FAIL",
                "detail": detail,
            }
    command_checks = cargo_checks()
    tracked = subprocess.run(
        ["git", "ls-files", "sources/*.pdf"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    source_violation = tracked.returncode == 0 and bool(tracked.stdout.strip())
    report = {
        "schema_version": 1,
        "staging": staging,
        "rows": rows,
        "commands": command_checks,
        "sources_tracked": source_violation,
        "passed": (
            all(row["status"] == "PASS" for row in rows if row["scope"] == "portable")
            and all(
                row["behavioral"]["status"] == "PASS"
                for row in rows
                if "behavioral" in row
            )
            and not source_violation
            and all(check["status"] == "PASS" for check in command_checks)
        ),
    }
    print(json.dumps(report, indent=2, ensure_ascii=False))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
