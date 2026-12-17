"""Exercise the 3MF part storage proposal on local samples, without a bucket."""

import argparse
import hashlib
import json
import shutil
import sys
import tempfile
import zipfile
from pathlib import Path
from typing import NamedTuple


class Part(NamedTuple):
    digest: str
    size: int


def fingerprint(source, destination=None):
    digest = hashlib.sha256()
    size = 0
    for block in iter(lambda: source.read(1024 * 1024), b""):
        digest.update(block)
        size += len(block)
        if destination is not None:
            destination.write(block)
    return Part(digest.hexdigest(), size)


def manifest(path, blob_dir=None):
    parts = {}
    with zipfile.ZipFile(path) as package:
        for entry in package.infolist():
            if entry.is_dir():
                continue
            name = entry.filename
            if name in parts:
                raise ValueError(f"Duplicate package part: {name}")
            with package.open(entry) as source:
                if blob_dir is None:
                    part = fingerprint(source)
                else:
                    staged = blob_dir / "incoming"
                    with staged.open("wb") as destination:
                        part = fingerprint(source, destination)
                    blob = blob_dir / part.digest
                    if not blob.exists():
                        staged.replace(blob)
            parts[name] = part
    if not {"[Content_Types].xml", "_rels/.rels"} <= parts.keys():
        raise ValueError(f"{path} is missing 3MF package parts")
    return parts


def assemble(path, parts, blob_dir):
    with zipfile.ZipFile(path, "x") as package:
        for name, part in parts.items():
            entry = zipfile.ZipInfo(name)
            entry.file_size = part.size
            entry.compress_type = zipfile.ZIP_DEFLATED
            with (blob_dir / part.digest).open("rb") as source, package.open(entry, "w") as destination:
                shutil.copyfileobj(source, destination)


def blob_sizes(parts):
    return {part.digest: part.size for part in parts.values()}


def compare(original, revised):
    old_blobs = blob_sizes(original)
    new_blobs = blob_sizes(revised)
    common = original.keys() & revised.keys()
    unchanged = {name for name in common if original[name] == revised[name]}
    return {
        "unchanged_paths": sorted(unchanged),
        "changed_paths": sorted(common - unchanged),
        "added_paths": sorted(revised.keys() - original.keys()),
        "removed_paths": sorted(original.keys() - revised.keys()),
        "reused_part_count": sum(part.digest in old_blobs for part in revised.values()),
        "part_count": len(revised),
        "unique_part_bytes": sum(new_blobs.values()),
        "new_unique_part_bytes": sum(new_blobs[digest] for digest in new_blobs.keys() - old_blobs.keys()),
    }


def check(original, output, revision):
    if output.exists():
        raise ValueError(f"Output already exists: {output}")
    with tempfile.TemporaryDirectory(prefix="prism3d-3mf-") as temp:
        root = Path(temp)
        blobs = root / "blobs"
        blobs.mkdir()
        parts = manifest(original, blobs)
        rebuilt = root / "rebuilt.3mf"
        assemble(rebuilt, parts, blobs)
        if manifest(rebuilt) != parts:
            raise ValueError("Rebuilt package does not match the original part paths and bytes")
        report = {
            "round_trip": {
                "part_count": len(parts),
                "unique_part_bytes": sum(blob_sizes(parts).values()),
                "original_zip_bytes": original.stat().st_size,
                "rebuilt_zip_bytes": rebuilt.stat().st_size,
            }
        }
        if revision is not None:
            report["revision"] = compare(parts, manifest(revision))
        with rebuilt.open("rb") as source, output.open("xb") as destination:
            shutil.copyfileobj(source, destination)
        return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("original", type=Path)
    parser.add_argument("rebuilt", type=Path, help="new path for the rebuilt 3MF")
    parser.add_argument("--revision", type=Path, help="optional 3MF saved after rearranging the original")
    args = parser.parse_args()
    try:
        report = check(args.original, args.rebuilt, args.revision)
    except (OSError, ValueError, RuntimeError, zipfile.BadZipFile) as error:
        print(error, file=sys.stderr)
        return 1
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
