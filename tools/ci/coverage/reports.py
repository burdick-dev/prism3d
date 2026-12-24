"""Prepare and validate coverage evidence, and upload the validated reports to Repowise."""

import argparse
import json
import os
import sys
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.coverage.owner_lcov import assemble_web, check_report, partition, read_text
from tools.ci.coverage.owners import Owner, read_owners, select
from tools.process import ToolError, exit_status
from tools.repowise import Reply, post_form, request_token

ENDPOINT = "https://api.repowise.dev/ci/coverage"


def entries(root: Path, expected: set[str]) -> None:
    """A report set cannot contain unselected entries or omit a selected owner."""
    present = {entry.name for entry in root.iterdir()} if root.is_dir() and not root.is_symlink() else set()
    missing, extra = expected - present, present - expected
    if missing or extra:
        changes = [f"missing {', '.join(sorted(missing))}"] if missing else []
        if extra:
            changes.append(f"unexpected {', '.join(sorted(extra))}")
        raise ToolError(f"{root}: {'; '.join(changes)}")


def web_inputs(root: Path, owners: Sequence[Owner]) -> dict[str, Path]:
    """Collect the release input and one raw Bun input per selected web owner."""
    expected = {"release", *(owner.flag for owner in owners if owner.language == "web")}
    entries(root, expected)
    reports = {}
    for name in sorted(expected):
        directory = root / name
        entries(directory, {"lcov.info"})
        path = directory / "lcov.info"
        if not path.is_file() or path.is_symlink():
            raise ToolError(f"Expected a regular LCOV input file: {path}")
        reports[name] = path
    return reports


def build_reports(
    selected: Sequence[Owner],
    rust: Path | None,
    web: Sequence[Path],
    *,
    repo: Path,
    workspace: Path,
    allow_empty_web: frozenset[Path] = frozenset(),
) -> dict[Owner, str]:
    """Preserve LLVM counters and coalesce Bun counters before filling missing web sources."""
    rust_owners = [owner for owner in selected if owner.language == "rust"]
    web_owners = [owner for owner in selected if owner.language == "web"]
    if bool(rust_owners) != (rust is not None) or bool(web_owners) != bool(web):
        raise ToolError("Raw Rust and web LCOV inputs must match the selected coverage owners")
    reports: dict[Owner, str] = {}
    if rust is not None:
        reports.update(
            (owner, "".join(sections)) for owner, sections in partition(rust_owners, [rust], workspace).items()
        )
    for owner, sections in partition(web_owners, web, workspace, allow_empty=allow_empty_web).items():
        reports[owner] = assemble_web(owner, sections, repo)
    for owner, text in reports.items():
        check_report(text, owner, Path(f"{owner.flag}.lcov"))
    return reports


def pack(args: argparse.Namespace, env: Mapping[str, str]) -> None:
    owners = select(args.owners, read_owners())
    raw = web_inputs(args.web_root, owners) if args.web_root is not None else {}
    # Production's current web path may have no modules imported by its owner suite.
    allow_empty = frozenset(raw[name] for name in ("production-web",) if name in raw)
    workspace = Path(env.get("GITHUB_WORKSPACE", Path.cwd()))
    reports = build_reports(
        owners,
        args.rust,
        list(raw.values()) if raw else args.web,
        repo=Path.cwd(),
        workspace=workspace,
        allow_empty_web=allow_empty,
    )
    args.out.mkdir(parents=True)
    for owner, text in reports.items():
        (args.out / f"{owner.flag}.lcov").write_text(text, encoding="utf-8")


def validated(root: Path, owners: Sequence[Owner]) -> dict[Owner, str]:
    """Read exactly one nonempty, correctly attributed LCOV report per selected owner."""
    expected = {f"{owner.flag}.lcov": owner for owner in owners}
    if not expected:
        raise ToolError("No coverage reports selected")
    entries(root, set(expected))
    reports = {}
    for name, owner in expected.items():
        path = root / name
        if not path.is_file() or path.is_symlink():
            raise ToolError(f"Expected a regular LCOV report: {path}")
        reports[owner] = read_text(path)
        check_report(reports[owner], owner, path)
    return reports


def form_fields(env: Mapping[str, str]) -> dict[str, str]:
    """Describe the run the reports came from."""
    return {
        "repository": env["GITHUB_REPOSITORY"],
        "head_sha": env["HEAD_SHA"],
        "pr_number": env.get("PR_NUMBER", ""),
        "event": env["GITHUB_EVENT_NAME"],
        "run_url": env["RUN_URL"],
        "workspace": env["GITHUB_WORKSPACE"],
    }


def send_to_repowise(
    reports: Mapping[Owner, str],
    env: Mapping[str, str],
    token: Callable[[], str | None],
    post: Callable[[Mapping[str, str], Sequence[tuple[str, Path]], str | None], Reply],
) -> bool:
    """Keep the existing Repowise multipart contract: one LCOV for each selected language."""
    with TemporaryDirectory(prefix="repowise-coverage-") as directory:
        files = []
        for language in ("rust", "web"):
            text = "".join(text for owner, text in reports.items() if owner.language == language)
            if text:
                path = Path(directory) / language / "lcov.info"
                path.parent.mkdir()
                path.write_text(text, encoding="utf-8")
                files.append(("report", path))
        reply = post(form_fields(env), files, token())
    return reply.status is not None and 200 <= reply.status < 300


def post_coverage(fields: Mapping[str, str], files: Sequence[tuple[str, Path]], bearer: str | None) -> Reply:
    reply = post_form(ENDPOINT, fields, files, bearer, timeout=60)
    print(reply.body)
    return reply


def publish_inputs(command: str, env: Mapping[str, str]) -> None:
    configured = read_owners()
    owners = select(env.get("COVERAGE_OWNERS", ""), configured)
    if env.get("GITHUB_EVENT_NAME") == "push" and len(owners) != len(configured):
        raise ToolError("Main coverage must publish every owner flag")
    directory = env.get("REPORTS_DIR")
    if not directory:
        raise ToolError("Missing owner coverage reports directory (REPORTS_DIR)")
    reports = validated(Path(directory), owners)
    if command == "validate":
        if destination := env.get("GITHUB_OUTPUT"):
            with Path(destination).open("a", encoding="utf-8") as outputs:
                outputs.write(f"owners={json.dumps([owner.flag for owner in owners])}\n")
    elif not send_to_repowise(reports, env, lambda: request_token(env), post_coverage):
        print("::warning::Repowise: coverage upload failed; see the message above.")


def main(argv: Sequence[str]) -> int:
    """Pack raw files or validate and publish the selected reports given to the composite action."""
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("validate")
    commands.add_parser("repowise")
    packing = commands.add_parser("pack")
    packing.add_argument("--owners", required=True)
    packing.add_argument("--out", type=Path, required=True)
    packing.add_argument("--rust", type=Path)
    web = packing.add_mutually_exclusive_group()
    web.add_argument("--web", type=Path, default=[], action="append")
    web.add_argument("--web-root", type=Path)
    args = parser.parse_args(argv)

    def run() -> None:
        try:
            if args.command == "pack":
                pack(args, os.environ)
            else:
                publish_inputs(args.command, os.environ)
        except OSError as error:
            raise ToolError(str(error)) from error

    return exit_status(run)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
