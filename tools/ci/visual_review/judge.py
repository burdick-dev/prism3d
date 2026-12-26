"""Ask the configured vision provider for advice, never a replacement review."""

import os
import re
from collections.abc import Callable, Mapping
from dataclasses import dataclass, field
from http.client import HTTPException
from itertools import groupby

from tools.ci.visual_review import anthropic
from tools.ci.visual_review.github import Target
from tools.ci.visual_review.prompt import MAX_ITEMS, Context, Prompt, context, prepare
from tools.ci.visual_review.rules import Assessment, Change, Skip
from tools.process import ToolError

Provider = Callable[[Prompt, str, str], dict[str, Assessment]]
PROVIDERS: dict[str, Provider] = {"anthropic": anthropic.advise}
INVALID = (ValueError, TypeError, LookupError, AttributeError, RecursionError, OverflowError)
KEY = "VISUAL_REVIEW_API_KEY"


@dataclass(frozen=True)
class Settings:
    provider: Provider
    model: str
    key: str = field(repr=False)


def settings(env: Mapping[str, str]) -> Settings | Skip | None:
    key = env.get(KEY, "")
    if not key:
        return None
    provider = PROVIDERS.get(env.get("VISUAL_REVIEW_PROVIDER", ""))
    model = env.get("VISUAL_REVIEW_MODEL", "")
    if not provider or not re.fullmatch(r"[\w.-]{0,96}", model, re.ASCII):
        return Skip.CONFIG
    if not re.fullmatch(r"[!-~]{1,512}", key):
        return Skip.CONFIG
    return Settings(provider, model, key)


@dataclass
class Budget:
    """Retries spend both budgets, even when the provider never returns a response."""

    calls: int = 4
    image_bytes: int = 4 * 1024 * 1024

    def reserve(self, prompt: Prompt) -> bool:
        size = len(prompt.before) + len(prompt.after)
        if self.calls < 1 or self.image_bytes < size:
            return False
        self.calls -= 1
        self.image_bytes -= size
        return True


def skipped(changes: tuple[Change, ...], reason: Skip) -> dict[str, Assessment]:
    return {change.key: Assessment(skip=reason) for change in changes}


def sensitive(text: str) -> bool:
    secrets = (os.environ.get(name) for name in (KEY, "GITHUB_TOKEN", "RWX_ACCESS_TOKEN"))
    return any(value and value in text for value in secrets)


def safe_result(result: dict[str, Assessment]) -> dict[str, Assessment] | Skip:
    if any(sensitive(item.summary) for item in result.values()):
        return Skip.PROVIDER
    return result


def attempt(config: Settings, budget: Budget, prompt: Prompt) -> dict[str, Assessment] | Skip:
    for _ in range(2):
        if not budget.reserve(prompt):
            return Skip.LIMIT
        try:
            return safe_result(config.provider(prompt, config.model, config.key))
        except (ConnectionError, TimeoutError):
            continue
    return Skip.PROVIDER


def batch(
    config: Settings,
    budget: Budget,
    task: Context,
    changes: tuple[Change, ...],
    patches: dict[str, str],
    images: dict[str, bytes],
) -> dict[str, Assessment]:
    try:
        prompt = prepare(task, changes, patches, images)
        if sensitive(prompt.text):
            return skipped(changes, Skip.CONTEXT)
    except INVALID:
        return skipped(changes, Skip.CONTEXT)
    try:
        result = attempt(config, budget, prompt)
    except (*INVALID, OSError, HTTPException):
        return skipped(changes, Skip.PROVIDER)
    return skipped(changes, result) if isinstance(result, Skip) else result


def linked_context(pr: Target) -> Context | Skip:
    try:
        return context(pr)
    except (*INVALID, ToolError, OSError, HTTPException):
        return Skip.CONTEXT


def advise(
    pr: Target, code: tuple[Change, ...], patches: dict[str, str], images: dict[str, bytes]
) -> dict[str, Assessment]:
    config = settings(os.environ)
    if config is None:
        return {}
    if isinstance(config, Skip):
        return skipped(code, config)
    task = linked_context(pr)
    if isinstance(task, Skip):
        return skipped(code, task)
    return groups(config, task, code, patches, images)


def groups(
    config: Settings, task: Context, code: tuple[Change, ...], patches: dict[str, str], images: dict[str, bytes]
) -> dict[str, Assessment]:
    budget = Budget()
    results = {}
    for _, group in groupby(code, key=lambda c: (c.screen, c.profile)):
        changes = tuple(group)
        results.update(batch(config, budget, task, changes[:MAX_ITEMS], patches, images))
        results.update(skipped(changes[MAX_ITEMS:], Skip.LIMIT))
    return results
