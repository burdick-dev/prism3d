"""Calendar versions shared by the alpha packager and publisher (ADR 0032)."""

import re

# The protected tag includes a leading v. Keep the existing 128-character
# limit including that prefix, even when staging a bare package version.
MAX_VERSION_LENGTH = 127
ALPHA = re.compile(r"([1-9][0-9]{3})\.([1-9]|1[0-2])\.(0|[1-9][0-9]*)-alpha\.([1-9][0-9]*)")


def alpha_key(version: str) -> tuple[int, int, int, int] | None:
    """Order valid package versions by release line and counter, never by the runner's clock."""
    match = ALPHA.fullmatch(version)
    if not match or len(version) > MAX_VERSION_LENGTH:
        return None
    year, month, revision, counter = match.groups()
    return int(year), int(month), int(revision), int(counter)
