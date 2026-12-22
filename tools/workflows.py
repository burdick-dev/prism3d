"""Read workflow and action files as data, for tests that run a step or check how jobs are wired."""

import json
from typing import Any

from tools.process import ROOT, output


def load(path: str) -> Any:  # noqa: ANN401 -- a parsed YAML document has no fixed shape
    """Parse a YAML file under the repository root. `yq` does the parsing; the standard library cannot."""
    return json.loads(output(["yq", "-o=json", ".", ROOT / path]))


def step(job: dict[str, Any], *, step_id: str | None = None, name: str | None = None) -> dict[str, Any]:
    """Find the one step in a job with this id or this name."""
    steps: list[dict[str, Any]] = job["steps"]
    (found,) = [
        item for item in steps if (step_id and item.get("id") == step_id) or (name and item.get("name") == name)
    ]
    return found
