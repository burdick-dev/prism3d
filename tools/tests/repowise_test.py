import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.repowise import multipart, request_token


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
