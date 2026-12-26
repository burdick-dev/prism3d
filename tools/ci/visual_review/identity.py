"""Prove to a provider that this is the review job, with no stored credential.

GitHub signs a short-lived token that names the repository, branch and environment of the running
job. A provider that trusts GitHub exchanges it for its own short-lived access token.
"""

import json
import re
from collections.abc import Mapping
from dataclasses import dataclass
from urllib.parse import urlencode, urlsplit

from tools.ci.visual_review import https

# GitHub sets both in a job that has the `id-token: write` permission.
REQUEST_URL = "ACTIONS_ID_TOKEN_REQUEST_URL"
REQUEST_TOKEN = "ACTIONS_ID_TOKEN_REQUEST_TOKEN"
RUNNER_HOSTS = ".actions.githubusercontent.com"
NAME = r"[\w-]{1,128}"


@dataclass(frozen=True)
class Identity:
    """Public identifiers of the provider's rule for this job. None of them is a secret."""

    rule: str
    organization: str
    workspace: str = ""

    def valid(self) -> bool:
        required = all(re.fullmatch(NAME, value, re.ASCII) for value in (self.rule, self.organization))
        return required and bool(re.fullmatch(NAME, self.workspace or "-", re.ASCII))


def runner_token(audience: str, env: Mapping[str, str]) -> str:
    """A new token for one audience. A provider accepts each token once, so never keep or reuse it."""
    address = urlsplit(env.get(REQUEST_URL, ""))
    host = address.hostname or ""
    bearer = env.get(REQUEST_TOKEN, "")
    if address.scheme != "https" or address.port or not host.endswith(RUNNER_HOSTS) or not bearer:
        raise ValueError
    route = f"{address.path}?{address.query}&{urlencode({'audience': audience})}"
    reply = https.send(host, "GET", route, None, {"authorization": f"Bearer {bearer}"})
    token: str = json.loads(reply)["value"]
    if not re.fullmatch(r"[\w-]+\.[\w-]+\.[\w-]+", token, re.ASCII):
        raise ValueError
    return token
