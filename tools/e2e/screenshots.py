"""Check or refresh published documentation assets from a complete Playwright capture."""

import os
from pathlib import Path

from tools.process import ToolError

OUTPUT = Path("e2e/test-results/screenshots")
PRODUCT = Path("site/src/assets/product")
PRODUCT_NAMES = (
    f"{screen}-{size}-{theme}.png"
    for screen in ("printers", "detail", "spools")
    for size in ("desk", "phone")
    for theme in ("light", "dark")
)
CAPTURES = {
    **{PRODUCT / name: Path("product") / name for name in PRODUCT_NAMES},
    Path("apps/printers/help/detail-desk-light.png"): Path("product/detail-desk-light.png"),
    Path("apps/filament/help/library-label.png"): Path("library-label.png"),
    Path("apps/projects/help/revision-map.png"): Path("revision-map.png"),
}


def read_capture(capture: Path) -> bytes:
    if not capture.is_file() or capture.is_symlink():
        raise ToolError(f"Expected a regular screenshot file: {capture}")
    data = capture.read_bytes()
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        raise ToolError(f"Expected a captured PNG: {capture}")
    return data


def refresh(root: Path, *, write: bool) -> list[Path]:
    """Read every required capture before replacing any published file. Never copy test attachments."""
    changes = {}
    for destination, source in CAPTURES.items():
        data = read_capture(root / OUTPUT / source)
        target = root / destination
        if target.is_symlink():
            raise ToolError(f"Refusing a linked screenshot destination: {target}")
        if not target.exists() or target.read_bytes() != data:
            changes[destination] = data
    if write:
        for destination, data in changes.items():
            (root / destination).parent.mkdir(parents=True, exist_ok=True)
            (root / destination).write_bytes(data)
    return list(changes)


def finish(root: Path, *, write: bool) -> None:
    try:
        changed = refresh(root, write=write)
        if not changed:
            print(f"All {len(CAPTURES)} documentation screenshots are current.")
            return
        paths = ", ".join(map(str, changed))
        if write:
            print(f"Updated documentation screenshots: {paths}")
            return
        message = f"Stale documentation screenshots: {paths}. Review and run sh e2e/run-screenshots.sh --write."
        print(f"Warning: {message}")
        if directory := os.environ.get("RWX_WARNINGS"):
            (Path(directory) / "screenshots").write_text(message)
        if os.environ.get("GITHUB_ACTIONS"):
            print(f"::warning::{message}")
    except OSError as error:
        raise ToolError(f"Could not process documentation screenshots: {error}") from error
