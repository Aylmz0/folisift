#!/usr/bin/env python3
"""Build and verify the release sidecar manifest.

The archive carries one `SIDECARS.sha256` file covering every bundled file:
the binary, PDFium, D2, the Model2Vec model directory and the offline OCR
assets. `write` fails closed when an artifact, a model manifest or an expected
hash is missing; it never invents a hash for an absent file.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

MANIFEST_NAME = "SIDECARS.sha256"
SUMMARY_NAME = "SIDECARS.txt"


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def files_under(path: Path) -> list[Path]:
    if path.is_file():
        return [path]
    if not path.is_dir():
        return []
    return sorted(item for item in path.rglob("*") if item.is_file())


def parse_artifact(value: str) -> tuple[str, str, str, str]:
    try:
        name, rest = value.split("=", 1)
        kind, rest = rest.split(":", 1)
        path, version = rest.rsplit(":", 1)
    except ValueError as error:
        raise SystemExit(
            f"error: --artifact must be name=file|dir:path:version, got {value!r}"
        ) from error
    if kind not in {"file", "dir"} or not name or not path or not version:
        raise SystemExit(
            f"error: --artifact must be name=file|dir:path:version, got {value!r}"
        )
    return name, kind, path, version


def verify_model_manifest(directory: Path) -> None:
    manifest_path = directory / "manifest.json"
    if not manifest_path.is_file():
        raise SystemExit(
            f"error: {directory} has no manifest.json; a directory sidecar needs a hash manifest"
        )
    try:
        manifest = json.loads(manifest_path.read_text())
    except json.JSONDecodeError as error:
        raise SystemExit(f"error: {manifest_path}: invalid JSON: {error}") from error
    files = manifest.get("files")
    if not isinstance(files, dict) or not files:
        raise SystemExit(f"error: {manifest_path} has no files map")
    for name, entry in sorted(files.items()):
        expected = entry.get("sha256") if isinstance(entry, dict) else None
        if not expected:
            raise SystemExit(f"error: {manifest_path}: {name} has no sha256")
        target = directory / name
        if not target.is_file():
            raise SystemExit(f"error: {manifest_path} lists missing file {target}")
        actual = sha256_file(target)
        if actual != expected:
            raise SystemExit(
                f"error: {target} hash mismatch: expected {expected}, got {actual}"
            )
        size = entry.get("bytes")
        if isinstance(size, int) and target.stat().st_size != size:
            raise SystemExit(
                f"error: {target} size mismatch: expected {size}, got {target.stat().st_size}"
            )


def command_write(args: argparse.Namespace) -> int:
    root = Path(args.root).resolve()
    if not root.is_dir():
        raise SystemExit(f"error: staging root is not a directory: {root}")
    artifacts = []
    entries: dict[str, str] = {}
    for raw in args.artifact:
        name, kind, relative, version = parse_artifact(raw)
        target = (root / relative).resolve()
        if root not in target.parents and target != root:
            raise SystemExit(f"error: artifact {name} escapes the staging root: {relative}")
        files = files_under(target)
        if not files:
            raise SystemExit(f"error: artifact {name} is missing or empty: {relative}")
        if kind == "file" and not target.is_file():
            raise SystemExit(f"error: artifact {name} must be a file: {relative}")
        if kind == "dir" and not target.is_dir():
            raise SystemExit(f"error: artifact {name} must be a directory: {relative}")
        if kind == "dir" and (target / "manifest.json").is_file():
            verify_model_manifest(target)
        for file in files:
            relative_file = file.relative_to(root).as_posix()
            digest = sha256_file(file)
            if entries.setdefault(relative_file, digest) != digest:
                raise SystemExit(f"error: duplicate sidecar path with different hashes: {relative_file}")
        artifacts.append(
            {
                "name": name,
                "kind": kind,
                "path": relative,
                "version": version,
                "files": len(files),
            }
        )
    if not entries:
        raise SystemExit("error: no sidecar files were staged")

    manifest = root / MANIFEST_NAME
    manifest.write_text(
        "".join(f"{digest}  {path}\n" for path, digest in sorted(entries.items()))
    )
    summary = [
        "# Folisift release sidecars",
        "schema: 1",
        f"files: {len(entries)}",
    ]
    summary.extend(
        f"artifact: {item['name']} kind={item['kind']} version={item['version']} "
        f"path={item['path']} files={item['files']}"
        for item in artifacts
    )
    (root / SUMMARY_NAME).write_text("\n".join(summary) + "\n")
    print(json.dumps({"manifest": str(manifest), "files": len(entries), "artifacts": artifacts}))
    return 0


def command_verify(args: argparse.Namespace) -> int:
    root = Path(args.root).resolve()
    manifest = root / MANIFEST_NAME
    if not manifest.is_file():
        raise SystemExit(f"error: sidecar manifest is missing: {manifest}")
    checked = 0
    for number, line in enumerate(manifest.read_text().splitlines(), start=1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split(maxsplit=1)
        if len(parts) != 2:
            raise SystemExit(f"error: {manifest}:{number}: malformed line")
        expected, relative = parts
        relative = relative.lstrip("*")
        path = (root / relative).resolve()
        if root not in path.parents and path != root:
            raise SystemExit(f"error: {manifest}:{number}: path escapes root: {relative}")
        if not path.is_file():
            raise SystemExit(f"error: {manifest}:{number}: missing file {relative}")
        actual = sha256_file(path)
        if actual != expected:
            raise SystemExit(
                f"error: {manifest}:{number}: hash mismatch for {relative}: "
                f"expected {expected}, got {actual}"
            )
        checked += 1
    if checked == 0:
        raise SystemExit(f"error: sidecar manifest has no entries: {manifest}")
    print(json.dumps({"manifest": str(manifest), "verified": checked}))
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)
    write = subparsers.add_parser("write", help="hash staged artifacts and write the manifest")
    write.add_argument("--root", required=True)
    write.add_argument(
        "--artifact",
        action="append",
        default=[],
        metavar="NAME=KIND:PATH:VERSION",
    )
    write.set_defaults(func=command_write)
    verify = subparsers.add_parser("verify", help="verify every file in the manifest")
    verify.add_argument("--root", required=True)
    verify.set_defaults(func=command_verify)
    args = parser.parse_args()
    if args.command == "write" and not args.artifact:
        parser.error("write needs at least one --artifact")
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
