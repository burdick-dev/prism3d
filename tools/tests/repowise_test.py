import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.repowise import Reply, multipart, post_form, request_token


class Form(unittest.TestCase):
    def test_the_form_carries_each_field_then_each_file_between_boundaries(self) -> None:
        with TemporaryDirectory() as directory:
            profile = Path(directory) / "profile"
            profile.write_text("catalog::open 1\n")
            body = multipart({"workload": "a b"}, [("evidence", profile)], "BOUNDARY")
        self.assertEqual(
            body,
            b'--BOUNDARY\r\nContent-Disposition: form-data; name="workload"\r\n\r\na b\r\n'
            b'--BOUNDARY\r\nContent-Disposition: form-data; name="evidence"; filename="profile"\r\n'
            b"Content-Type: application/octet-stream\r\n\r\ncatalog::open 1\n\r\n"
            b"--BOUNDARY--\r\n",
        )

    def test_a_job_without_an_oidc_endpoint_has_no_token_and_asks_no_one(self) -> None:
        self.assertIsNone(request_token({}))


class Redirect(unittest.TestCase):
    def test_a_redirect_is_the_answer_and_the_bearer_token_is_not_sent_on(self) -> None:
        followed: list[str] = []

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self) -> None:
                self.rfile.read(int(self.headers["Content-Length"]))
                self.send_response(307)
                self.send_header("Location", "/elsewhere")
                self.send_header("Content-Length", "0")
                self.end_headers()

            def do_GET(self) -> None:
                followed.append(self.path)
                self.send_response(200)
                self.send_header("Content-Length", "0")
                self.end_headers()

            def log_message(self, *_args: object) -> None:
                pass

        server = HTTPServer(("127.0.0.1", 0), Handler)
        self.addCleanup(server.server_close)
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)

        reply = post_form(f"http://127.0.0.1:{server.server_port}/upload", {"a": "b"}, [], "token", 5)

        self.assertEqual(reply, Reply(307, ""))
        self.assertEqual(followed, [])
