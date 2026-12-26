"""Ask the configured vision provider for advice, never a replacement review."""

import os
import re
from collections.abc import Callable, Mapping
from dataclasses import dataclass, field, replace
from http.client import HTTPException
from itertools import groupby

from tools.ci.visual_review import anthropic, identity
from tools.ci.visual_review.github import Target
from tools.ci.visual_review.identity import Identity
from tools.ci.visual_review.prompt import MAX_ITEMS, Context, Prompt, context, prepare
from tools.ci.visual_review.rules import Assessment, Change, Skip
from tools.process import ToolError

INVALID = (ValueError, TypeError, LookupError, AttributeError, RecursionError, OverflowError)
RULE = "VISUAL_REVIEW_FEDERATION_RULE"
ORGANIZATION = "VISUAL_REVIEW_ORGANIZATION"
WORKSPACE = "VISUAL_REVIEW_WORKSPACE"


@dataclass(frozen=True)
class Provider:
    sign_in: Callable[[Identity], str]
    advise: Callable[[Prompt, str, str], dict[str, Assessment]]


PROVIDERS = {"anthropic": Provider(anthropic.sign_in, anthropic.advise)}


@dataclass(frozen=True)
class Settings:
    provider: Provider
    model: str
    identity: Identity
    token: str = field(default="", repr=False)


def settings(env: Mapping[str, str]) -> Settings | Skip | None:
    """No federation rule means the judge is off. Nothing here is a secret."""
    rule = env.get(RULE, "")
    if not rule:
        return None
    provider = PROVIDERS.get(env.get("VISUAL_REVIEW_PROVIDER", ""))
    model = env.get("VISUAL_REVIEW_MODEL", "")
    who = Identity(rule, env.get(ORGANIZATION, ""), env.get(WORKSPACE, ""))
    if not provider or not who.valid() or not re.fullmatch(r"[\w.-]{0,96}", model, re.ASCII):
        return Skip.CONFIG
    return Settings(provider, model, who)


def signed(config: Settings) -> Settings | Skip:
    """Each try asks the runner for a new token, because a provider accepts one only once."""
    for _ in range(2):
        try:
            return replace(config, token=config.provider.sign_in(config.identity))
        except (ConnectionError, TimeoutError):
            continue
        except (*INVALID, OSError, HTTPException):
            break
    return Skip.PROVIDER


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


def sensitive(text: str, token: str) -> bool:
    names = ("GITHUB_TOKEN", "RWX_ACCESS_TOKEN", identity.REQUEST_TOKEN)
    secrets = (token, *(os.environ.get(name) for name in names))
    return any(value and value in text for value in secrets)


def safe_result(result: dict[str, Assessment], token: str) -> dict[str, Assessment] | Skip:
    if any(sensitive(item.summary, token) for item in result.values()):
        return Skip.PROVIDER
    return result


def attempt(config: Settings, budget: Budget, prompt: Prompt) -> dict[str, Assessment] | Skip:
    for _ in range(2):
        if not budget.reserve(prompt):
            return Skip.LIMIT
        try:
            return safe_result(config.provider.advise(prompt, config.model, config.token), config.token)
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
        if sensitive(prompt.text, config.token):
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
    ready = signed(config)
    if isinstance(ready, Skip):
        return skipped(code, ready)
    budget = Budget()
    results = {}
    for _, group in groupby(code, key=lambda c: (c.screen, c.profile)):
        changes = tuple(group)
        results.update(batch(ready, budget, task, changes[:MAX_ITEMS], patches, images))
        results.update(skipped(changes[MAX_ITEMS:], Skip.LIMIT))
    return results
