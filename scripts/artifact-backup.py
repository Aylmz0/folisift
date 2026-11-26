#!/usr/bin/env python3
"""Create or restore a hash-verified guide artifact backup (never sources/)."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile


def digest(path: Path) -> str:
    value = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(chunk)
    return value.hexdigest()


def safe_relative(value: str) -> Path:
    path = Path(value)
    if path.is_absolute() or ".." in path.parts or not path.parts:
        raise ValueError(f"unsafe manifest path: {value}")
    if path.parts[0] == "sources" or value.startswith("sources/"):
        raise ValueError("sources/ is immutable and cannot be backed up or restored")
    return path


def atomic_copy(source: Path, target: Path) -> None:
    target.parent.mkdir(parents=True, exist_ok=True)
    fd, name = tempfile.mkstemp(prefix=f".{target.name}.", dir=target.parent)
    os.close(fd)
    temporary = Path(name)
    try:
        shutil.copy2(source, temporary)
        with temporary.open("rb") as stream:
            os.fsync(stream.fileno())
        os.replace(temporary, target)
        directory = os.open(target.parent, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(directory)
        finally:
            os.close(directory)
    finally:
        temporary.unlink(missing_ok=True)


def backup(root: Path, guide: str, output: Path) -> None:
    guide_dir = root / "guides" / guide
    if not guide_dir.is_dir():
        raise ValueError(f"guide not found: {guide}")
    output.mkdir(parents=True, exist_ok=False)
    if output.resolve().is_relative_to(guide_dir.resolve()):
        raise ValueError("backup output must be outside the guide directory")
    files: list[Path] = [path for path in guide_dir.rglob("*") if path.is_file()]
    for cache_root in (root / "data/cache", root / "data/blocks"):
        if cache_root.is_dir():
            files.extend(path for path in cache_root.rglob("*") if path.is_file())
    config_path = guide_dir / "config.json"
    if config_path.is_file():
        config = json.loads(config_path.read_text(encoding="utf-8"))
        configured = config.get("output")
        if isinstance(configured, str):
            candidate = (guide_dir / configured).resolve()
            if candidate.is_relative_to(root.resolve()) and candidate.is_file():
                files.append(candidate)
    records = []
    for path in sorted(set(files)):
        relative = path.relative_to(root).as_posix()
        safe_relative(relative)
        records.append(
            {"path": relative, "bytes": path.stat().st_size, "sha256": digest(path)}
        )
    manifest = {
        "schema_version": 1,
        "guide": guide,
        "files": records,
        "excluded": ["sources/"],
    }
    if config_path.is_file():
        atomic_copy(config_path, output / "snapshot" / "guides" / guide / "config.json")
    for record in records:
        source = root / record["path"]
        if source != config_path:
            atomic_copy(source, output / "snapshot" / record["path"])
    (output / "manifest.json").write_text(
        json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    print(json.dumps({"guide": guide, "files": len(records), "backup": str(output)}))


def restore(root: Path, guide: str, source: Path) -> None:
    manifest_path = source / "manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    if manifest.get("schema_version") != 1 or manifest.get("guide") != guide:
        raise ValueError("backup schema/guide mismatch")
    records = manifest.get("files")
    if not isinstance(records, list):
        raise ValueError("backup has no file list")
    (root / "data").mkdir(parents=True, exist_ok=True)
    staged = Path(tempfile.mkdtemp(prefix=".v6-restore-", dir=root / "data"))
    try:
        for record in records:
            relative = safe_relative(record["path"])
            allowed_prefix = (
                relative.parts[:2] == ("guides", guide)
                or relative.parts[:1] == ("output",)
                or relative.parts[:2] == ("data", "cache")
                or relative.parts[:2] == ("data", "blocks")
            )
            if not allowed_prefix:
                raise ValueError(f"backup path escapes guide/output/cache: {relative}")
            original = source / "snapshot" / relative
            if not original.is_file() or digest(original) != record["sha256"]:
                raise ValueError(f"backup hash mismatch: {relative}")
            target = staged / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(original, target)
        for record in sorted(
            records,
            key=lambda item: (
                0 if Path(item["path"]).name in ("config.json", "guide.md")
                else 1 if "visual" in item["path"] or "candidate" in item["path"] or "plan" in item["path"] or "ocr" in item["path"]
                else 2 if "diagram" in item["path"]
                else 3 if "cache" in item["path"]
                else 4 if item["path"].startswith("output/")
                else 5
            ),
        ):
            relative = safe_relative(record["path"])
            atomic_copy(staged / relative, root / relative)
            restored = root / relative
            if digest(restored) != record["sha256"]:
                raise ValueError(f"restored hash mismatch: {relative}")
        print(json.dumps({"guide": guide, "restored": len(records), "verified": True}))
    finally:
        shutil.rmtree(staged, ignore_errors=True)


def main() -> int:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="action", required=True)
    create = sub.add_parser("backup")
    create.add_argument("--guide", required=True)
    create.add_argument("--out", required=True, type=Path)
    recover = sub.add_parser("restore")
    recover.add_argument("--guide", required=True)
    recover.add_argument("--backup", required=True, type=Path)
    args = parser.parse_args()
    root = Path(os.environ.get("FOLISIFT_ROOT", Path.cwd())).resolve()
    try:
        if args.action == "backup":
            backup(root, args.guide, args.out.resolve())
        else:
            restore(root, args.guide, args.backup.resolve())
        return 0
    except (OSError, ValueError, KeyError, json.JSONDecodeError) as error:
        print(f"artifact-{args.action}: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
