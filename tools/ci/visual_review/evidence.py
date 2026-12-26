"""Download RWX artifacts and verify their identity and contents against GitHub."""

import base64
import json
import os
import re
import tarfile
from http.client import HTTPException
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from tools.ci.changes import visual_change
from tools.ci.coverage.from_rwx import DEFINITION, REPOSITORY
from tools.ci.visual_review import github, identity, judge
from tools.ci.visual_review.figma import TokenDiff
from tools.ci.visual_review.github import MergeHead, Target
from tools.ci.visual_review.prompt import patch_for
from tools.ci.visual_review.report import read_report
from tools.ci.visual_review.rules import Design, Note, Review, classify
from tools.design.figma_tokens import SIZE_GROUPS, TokenFormatError, Tokens, from_text, to_text
from tools.design.token_outputs import EXPORT
from tools.process import ToolError, run

INVALID = (
    OSError,
    HTTPException,
    LookupError,
    TypeError,
    ValueError,
    AttributeError,
    RecursionError,
    OverflowError,
    TokenFormatError,
    ToolError,
    tarfile.TarError,
)


def rwx(*args: str) -> str:
    withheld = ("GITHUB_TOKEN", identity.REQUEST_TOKEN, identity.REQUEST_URL)
    env = {k: v for k, v in os.environ.items() if k not in withheld}
    result = run(["rwx", *args], env=env, capture=True, check=False)
    if result.returncode or len(result.stdout) > github.MAX_RESPONSE:
        raise ValueError
    return result.stdout


def verify_identity(pr: Target, result: dict[str, Any]) -> None:
    expected = {
        "RepositorySlug": REPOSITORY,
        "DefinitionPath": DEFINITION,
        "Trigger": "github.pull_request",
        "CommitSha": pr.head,
        "RunID": pr.run_id,
    }
    if result.get("TargetedTaskKeys") or any(result[key] != value for key, value in expected.items()):
        raise ValueError


def verify_run(pr: Target, result: dict[str, Any]) -> None:
    verify_identity(pr, result)
    init = result["Init"]
    if (init["pr-number"], init["head-sha"], init["merge-sha"]) != (
        str(pr.number),
        pr.head,
        f"refs/pull/{pr.number}/merge",
    ):
        raise ValueError


def target(pr: MergeHead) -> Target | None:
    """Choose the newest run for this PR, not the newest run for a shared SHA."""
    for candidate, terminal in github.candidates(pr):
        try:
            result = json.loads(rwx("results", candidate.run_id, "--json"))
            verify_identity(candidate, result)
            if result["Init"]["pr-number"] != str(pr.number):
                continue
            verify_run(candidate, result)
        except INVALID:
            return None  # Unverifiable does not mean unrelated.
        return candidate if terminal else None
    return None


def require_task(result: dict[str, Any], key: str) -> None:
    (status,) = [t["Status"] for t in result["Tasks"] if t["Key"] == key]
    if status["Result"] != "succeeded" or status["FinishedSubStatus"] != "executed":
        raise ValueError


def verified_run(pr: Target) -> dict[str, Any]:
    if not pr.run_id:
        raise ValueError
    result: dict[str, Any] = json.loads(rwx("results", pr.run_id, "--json"))
    verify_run(pr, result)
    require_task(result, "selection")
    return result


def download(pr: Target, root: Path, task: str, key: str) -> Path:
    path = root / key
    rwx("artifacts", "download", pr.run_id, "--task", task, key, "--output", str(path))
    return path


def selection(pr: Target, root: Path) -> bool:
    path = download(pr, root, "selection", "selection")
    (flag,) = [line for line in path.read_text().splitlines() if line.startswith("visual=")]
    return {"visual=true": True, "visual=false": False}[flag]


def merge_files(pr: Target, merge: str, base: str) -> dict[str, str]:
    """GitHub compares a merge commit to its first parent, as RWX does."""
    files: dict[str, str] = {}
    for page in range(1, 31):
        commit = github.request(f"commits/{merge}?per_page=100&page={page}")
        if [p["sha"] for p in commit["parents"]] != [base, pr.head]:
            raise ValueError
        files.update({entry["filename"]: patch_for(entry) for entry in commit["files"]})
        files.update({entry["previous_filename"]: "" for entry in commit["files"] if "previous_filename" in entry})
        if len(commit["files"]) < 100:
            return files
    raise ValueError  # GitHub truncates at 3,000. Never rely on a partial file list.


def tested(pr: Target, root: Path) -> tuple[str, str, dict[str, str]]:
    merge, base, head = download(pr, root, "selection", "merge").read_text().split()
    if head != pr.head or not all(re.fullmatch("[0-9a-f]{40}", sha) for sha in (merge, base)):
        raise ValueError
    if merge != pr.merge:
        raise StaleMergeError
    # Page one also returns the diff against today's main. We need only ancestry.
    comparison = github.request(f"compare/{base}...main?per_page=1&page=2")
    if comparison["status"] not in ("identical", "ahead"):
        raise ValueError
    return merge, base, merge_files(pr, merge, base)


def tokens(sha: str) -> Tokens:
    content = github.request(f"contents/{EXPORT}?ref={sha}")
    if content["encoding"] != "base64" or content["size"] > 128 * 1024:
        raise ValueError
    raw = base64.b64decode(content["content"]).decode()
    parsed = from_text(raw)
    # from_text assumes generated units (px, not e.g. rem). Do not silently
    # substitute them for a different unit supplied in a PR.
    actual, canonical = json.loads(raw), json.loads(to_text(parsed))
    if any(actual[key] != canonical[key] for key in ("color", "type", *SIZE_GROUPS)):
        raise ValueError
    return parsed


def design(merge: str, base: str, files: set[str]) -> Design:
    if str(EXPORT) in files:
        return TokenDiff(tokens(base), tokens(merge)).match
    return lambda _: None


class StaleMergeError(ToolError):
    def __init__(self) -> None:
        super().__init__("Visual review: RWX tested a different merge; rerun RWX on the current pull request merge")


def review(pr: Target, intended: dict[str, str]) -> Review:
    """An evidence failure is neither a visual regression nor an empty report."""
    problem = Note.RUN
    try:
        result = verified_run(pr)
        with TemporaryDirectory() as directory:
            root = Path(directory)
            selected = selection(pr, root)
            problem = Note.MERGE
            merge, base, patches = tested(pr, root)
            files = set(patches)
            if not selected:
                return Review(note=Note.SELECTION if any(map(visual_change, files)) else Note.SKIPPED)
            problem = Note.REPORT
            require_task(result, "visual-report")
            report = read_report(download(pr, root, "visual-report", "visual-report"), base)
            if not report.changes:
                return Review()
            problem = Note.EXPORT
            match = design(merge, base, files)
            rules = Review(tuple(classify(change, match, files, intended) for change in report.changes))
    except StaleMergeError:
        raise
    except INVALID:
        return Review(note=problem)
    return rules.judged(lambda code: judge.advise(pr, code, patches, report.images))
