"""Authenticate to Repowise with GitHub OIDC and post a form. This contacts api.repowise.dev."""

import json
import urllib.error
import urllib.request
import uuid
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Reply:
    """What an endpoint answered. `status` is None when no answer arrived."""

    status: int | None
    body: str


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    """urllib would repeat the Authorization header to wherever a redirect points."""

    def redirect_request(self, *_args: object, **_kwargs: object) -> None:
        return None


_OPENER = urllib.request.build_opener(_NoRedirect)


def request_token(env: Mapping[str, str]) -> str | None:
    """Ask GitHub for an OIDC token whose audience is Repowise. None when the job cannot get one."""
    url = env.get("ACTIONS_ID_TOKEN_REQUEST_URL")
    if not url:
        return None
    headers = {"Authorization": f"bearer {env.get('ACTIONS_ID_TOKEN_REQUEST_TOKEN', '')}"}
    try:
        request = urllib.request.Request(url + "&audience=repowise", headers=headers)
        with _OPENER.open(request, timeout=15) as response:
            value = json.load(response).get("value")
    except (OSError, ValueError, AttributeError):
        return None
    return value if isinstance(value, str) and value else None


def multipart(fields: Mapping[str, str], files: Sequence[tuple[str, Path]], boundary: str) -> bytes:
    """Encode a form: each field, then each (name, file) as an attached part."""
    parts = [
        f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n{value}\r\n'.encode()
        for name, value in fields.items()
    ]
    for name, path in files:
        header = (
            f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"; filename="{path.name}"\r\n'
            "Content-Type: application/octet-stream\r\n\r\n"
        )
        parts.append(header.encode() + path.read_bytes() + b"\r\n")
    return b"".join(parts) + f"--{boundary}--\r\n".encode()


def post_form(
    url: str,
    fields: Mapping[str, str],
    files: Sequence[tuple[str, Path]],
    bearer: str | None,
    timeout: float,
) -> Reply:
    """Send the form. An HTTP error is still an answer; a transport error is not."""
    boundary = uuid.uuid4().hex
    headers = {"Content-Type": f"multipart/form-data; boundary={boundary}"}
    if bearer:
        headers["Authorization"] = f"Bearer {bearer}"
    request = urllib.request.Request(url, data=multipart(fields, files, boundary), headers=headers)
    try:
        with _OPENER.open(request, timeout=timeout) as response:
            return Reply(response.status, response.read().decode(errors="replace"))
    except urllib.error.HTTPError as error:
        with error:
            return Reply(error.code, error.read().decode(errors="replace"))
    except OSError:
        return Reply(None, "")
