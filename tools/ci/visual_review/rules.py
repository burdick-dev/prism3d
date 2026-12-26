"""Classify each measured difference before asking for advice on code changes."""

import hashlib
import json
from collections.abc import Callable, Mapping
from dataclasses import dataclass, replace
from enum import Enum


class Verdict(Enum):
    PASS = "success"
    NEUTRAL = "neutral"
    FAIL = "failure"


class Reason(Enum):
    FIGMA = "explained by Figma"
    CODE = "explained by code"
    UNEXPLAINED = "unexplained"
    CONTRADICTION = "contradicts Figma"
    INTENDED = "marked intended by"


class Advice(Enum):
    UNAVAILABLE = "not reviewed by a model"
    CONSISTENT = "consistent with the issue"
    SIDE_EFFECT = "possible side effect"


class Skip(Enum):
    CONFIG = "unsupported provider or model"
    NO_ISSUE = "no linked issue"
    MULTIPLE = "multiple linked issues"
    CONTEXT = "missing or unsuitable review context"
    LIMIT = "review budget exhausted"
    PROVIDER = "model unavailable or invalid response"


@dataclass(frozen=True)
class Assessment:
    advice: Advice = Advice.UNAVAILABLE
    summary: str = ""
    skip: Skip | None = None


@dataclass(frozen=True)
class Change:
    screen: str
    profile: str
    element: str
    name: str
    before: str
    after: str
    sources: frozenset[str]

    @property
    def key(self) -> str:
        identity = [self.screen, self.profile, self.element, self.name, self.before, self.after]
        return hashlib.sha256(json.dumps(identity).encode()).hexdigest()[:16]


@dataclass(frozen=True)
class Finding:
    change: Change
    reason: Reason
    evidence: str = ""
    assessment: Assessment = Assessment()

    @property
    def verdict(self) -> Verdict:
        if self.reason in (Reason.UNEXPLAINED, Reason.CONTRADICTION) or self.assessment.advice is Advice.SIDE_EFFECT:
            return Verdict.FAIL
        return Verdict.PASS if self.reason is Reason.FIGMA else Verdict.NEUTRAL


class Note(Enum):
    SKIPPED = "No web sources changed, so RWX did not request a render."
    RUN = "Could not verify this head's RWX run or its selection task."
    MERGE = "Could not verify the tested merge, both parents and changed files."
    SELECTION = "RWX did not render files that main counts as visual."
    REPORT = "The visual report is missing, expired, inconsistent or too large."
    EXPORT = "Could not read the tested Figma token diff."


@dataclass(frozen=True)
class Review:
    findings: tuple[Finding, ...] = ()
    note: Note | None = None

    @property
    def verdict(self) -> Verdict:
        if self.note:
            return Verdict.PASS if self.note is Note.SKIPPED else Verdict.NEUTRAL
        votes = {item.verdict for item in self.findings}
        if Verdict.FAIL in votes:
            return Verdict.FAIL
        return Verdict.NEUTRAL if Verdict.NEUTRAL in votes else Verdict.PASS

    def judged(self, judge: Callable[[tuple[Change, ...]], Mapping[str, Assessment]]) -> "Review":
        """A judge can annotate code only. It cannot replace classifications or the review."""
        code = tuple(item.change for item in self.findings if item.reason is Reason.CODE)
        if not code:
            return self
        results = judge(code)
        return Review(tuple(annotate(item, results) for item in self.findings))


def annotate(item: Finding, results: Mapping[str, Assessment]) -> Finding:
    if item.reason is not Reason.CODE or item.assessment.advice is Advice.SIDE_EFFECT:
        return item
    return replace(item, assessment=results.get(item.change.key, item.assessment))


Design = Callable[[Change], Finding | None]


def classify(
    change: Change,
    design: Design,
    files: set[str],
    intended: Mapping[str, str],
) -> Finding:
    if finding := design(change):
        return finding
    if sources := change.sources & files:
        return Finding(change, Reason.CODE, min(sources))
    if author := intended.get(change.key):
        return Finding(change, Reason.INTENDED, author)
    return Finding(change, Reason.UNEXPLAINED)
