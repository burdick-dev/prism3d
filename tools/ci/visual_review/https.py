"""One bounded HTTPS exchange with a named host. No redirects, and error bodies are never read."""

from http.client import HTTPSConnection

TIMEOUT_SECONDS = 20
MAX_RESPONSE = 64 * 1024


def send(host: str, method: str, route: str, body: bytes | None, headers: dict[str, str]) -> bytes:
    """A throttled or failing server raises ConnectionError. Any other refusal raises ValueError."""
    connection = HTTPSConnection(host, timeout=TIMEOUT_SECONDS)
    try:
        connection.request(method, route, body, headers)
        response = connection.getresponse()
        if response.status == 429 or response.status >= 500:
            raise ConnectionError
        if response.status != 200:
            raise ValueError
        data = response.read(MAX_RESPONSE + 1)
        if len(data) > MAX_RESPONSE:
            raise ValueError
        return data
    finally:
        connection.close()
