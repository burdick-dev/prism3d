"""Resolve the two trees used for local pull request checks."""

from collections.abc import Mapping
from dataclasses import dataclass

from tools.process import ToolError, output


@dataclass(frozen=True)
class MergeComparison:
    """Compare the exact tested merge tree to the base GitHub merged the PR into."""

    base_sha: str
    merge_sha: str


class MergeCheckoutError(ToolError):
    """The checkout does not describe the expected pull request merge."""


def tested_merge(env: Mapping[str, str]) -> MergeComparison:
    """Validate GitHub's checked-out merge and use its first parent, never the event base."""
    merge_sha, head_sha = env.get("GITHUB_SHA"), env.get("HEAD_SHA")
    if not merge_sha or not head_sha:
        raise MergeCheckoutError("Missing expected PR merge or head SHA (GITHUB_SHA and HEAD_SHA)")
    actual, *parents = output(["git", "rev-list", "--parents", "-n", "1", "HEAD"]).split()
    if actual != merge_sha:
        raise MergeCheckoutError(f"Expected PR merge checkout {merge_sha}, found {actual}")
    if len(parents) != 2:
        raise MergeCheckoutError(f"Expected two parents for PR merge {actual}; check out the merge with fetch-depth: 2")
    base, head = parents
    if head != head_sha:
        raise MergeCheckoutError(f"Expected PR head {head_sha} as second parent of {actual}, found {head}")
    return MergeComparison(base, actual)
