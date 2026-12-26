"""Plan calendar versions; only alpha versions qualify for packaging and publication (ADR 0032)."""

import enum
import re
from collections.abc import Iterable
from dataclasses import dataclass

from tools.process import ToolError

# The protected tag includes a leading v. Keep the existing 128-character
# limit including that prefix, even when staging a bare package version.
MAX_VERSION_LENGTH = 127
CHANNELS = ("dev", "alpha", "beta", "rc", "stable")
MONTH = re.compile(r"([1-9][0-9]{3})\.([1-9]|1[0-2])")
VERSION = re.compile(rf"{MONTH.pattern}\.(0|[1-9][0-9]*)(?:-({'|'.join(CHANNELS[:-1])})\.([1-9][0-9]*))?")


class Reason(enum.Enum):
    BAD_MONTH = "Expected a UTC month such as 2027.1"
    BAD_CHANNEL = "Expected one of " + ", ".join(CHANNELS)
    BAD_REVISION = "Expected a non-negative integer revision that fits a release tag"
    WOULD_MOVE_BACK = "Release line already taken or superseded; choose a later line"
    TOO_LONG = "Proposed version exceeds the 128-character tag limit"


class VersionError(ToolError):
    def __init__(self, reason: Reason) -> None:
        super().__init__(reason.value)
        self.reason = reason


@dataclass(frozen=True)
class _Version:
    line: tuple[int, int, int]
    channel: str
    counter: int

    def closes_line_for(self, channel: str) -> bool:
        return self.channel == "stable" or CHANNELS.index(self.channel) > CHANNELS.index(channel)


def _parse(version: str) -> _Version | None:
    if len(version) > MAX_VERSION_LENGTH or not (match := VERSION.fullmatch(version)):
        return None
    year, month, revision, channel, counter = match.groups()
    return _Version((int(year), int(month), int(revision)), channel or "stable", int(counter or 0))


def channel_key(version: str, channel: str) -> tuple[int, int, int, int] | None:
    """Compare versions only within the selected release channel."""
    parsed = _parse(version)
    if not parsed or parsed.channel != channel:
        return None
    return *parsed.line, parsed.counter


def alpha_key(version: str) -> tuple[int, int, int, int] | None:
    """Order valid package versions by release line and counter, never by the runner's clock."""
    return channel_key(version, "alpha")


def _next_counter(versions: list[_Version], line: tuple[int, int, int], channel: str) -> int:
    """Allow maintenance ahead of pending work, but never reopen a closed line or roll a channel back."""
    counter = 0
    for version in versions:
        if version.line >= line and version.closes_line_for(channel):
            raise VersionError(Reason.WOULD_MOVE_BACK)
        if version.channel != channel:
            continue
        if version.line > line:
            raise VersionError(Reason.WOULD_MOVE_BACK)
        if version.line == line:
            counter = max(counter, version.counter)
    return counter + 1


def validate(month: str, channel: str, revision: int | None) -> None:
    if not isinstance(month, str) or not MONTH.fullmatch(month):
        raise VersionError(Reason.BAD_MONTH)
    if channel not in CHANNELS:
        raise VersionError(Reason.BAD_CHANNEL)
    if revision is not None and (type(revision) is not int or not 0 <= revision < 10**MAX_VERSION_LENGTH):
        raise VersionError(Reason.BAD_REVISION)


def propose(tags: Iterable[str], month: str, channel: str, revision: int | None = None) -> str:
    """Continue or promote the latest line this month unless the owner selects a specific revision."""
    validate(month, channel, revision)
    year, number = map(int, month.split("."))
    versions = [v for tag in tags if tag.startswith("v") and (v := _parse(tag[1:]))]
    if revision is None:
        revision = max(
            (v.line[2] + v.closes_line_for(channel) for v in versions if v.line[:2] == (year, number)),
            default=0,
        )

    counter = _next_counter(versions, (year, number, revision), channel)
    base = f"{month}.{revision}"
    proposal = base if channel == "stable" else f"{base}-{channel}.{counter}"
    if len(proposal) > MAX_VERSION_LENGTH:
        raise VersionError(Reason.TOO_LONG)
    return proposal
