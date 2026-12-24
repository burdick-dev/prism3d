"""Exercise the compatibility gate's version, baseline, and failure handling."""

import json
import shutil
import unittest
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from subprocess import CompletedProcess
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools import process
from tools.ci import openapi_compatibility as gate

SHA = "0123456789abcdef" * 2 + "01234567"
BASE = ["--base", "HEAD^1"]


class Compatibility(unittest.TestCase):
    def test_both_contracts_use_the_same_base_and_either_can_fail_the_gate(self) -> None:
        for results in ((True, True), (False, True), (True, False)):
            with (
                self.subTest(results=results),
                redirect_stdout(StringIO()),
                patch.object(process, "output", side_effect=["oasdiff version 1.46.0\n", f"{SHA}\n"]) as output,
                patch.object(process, "run", return_value=CompletedProcess([], 0)),
                patch.object(gate, "compatible", side_effect=results) as check,
            ):
                self.assertEqual(gate.main(BASE), int(not all(results)))
                self.assertEqual(
                    output.call_args.args[0],
                    ["git", "rev-parse", "--verify", "--end-of-options", "HEAD^1^{commit}"],
                )
                self.assertEqual(
                    [call.args for call in check.call_args_list],
                    [
                        (f"{SHA}:apps/filament/service/api/{path}", f"apps/filament/service/api/{path}")
                        for path in ("v1.yaml", "spoolman/spoolman.yaml")
                    ],
                )

    def test_a_pre_move_base_still_compares_the_published_contract(self) -> None:
        with patch.object(process, "run", return_value=CompletedProcess([], 1)):
            self.assertEqual(gate.baseline(SHA, "v1.yaml"), f"{SHA}:crates/filament-service/api/v1.yaml")

    def test_missing_or_unpinned_tool_and_unavailable_base_fail_before_comparison(self) -> None:
        for outputs in (
            [FileNotFoundError(2, "No such file or directory", "oasdiff")],
            ["oasdiff version 1.45.0\n"],
            ["oasdiff version 1.46.0\n", process.ToolError("the base is not present")],
        ):
            with (
                self.subTest(outputs=outputs),
                redirect_stderr(StringIO()),
                patch.object(process, "output", side_effect=outputs),
                patch.object(gate, "compatible") as check,
            ):
                self.assertEqual(gate.main(BASE), 1)
                check.assert_not_called()


# The lint job installs the pinned release and runs this suite. The general tooling unit suite
# also runs without that executable, where the command boundary tests above still apply.
@unittest.skipUnless(shutil.which("oasdiff"), "oasdiff is installed by the API lint job")
class OasdiffPolicy(unittest.TestCase):
    def test_the_pinned_tool_rejects_breaks_but_allows_an_optional_response_property(self) -> None:
        cases: list[tuple[str, dict[str, object], bool]] = [
            ("removed route", {"paths": {}}, False),
            ("required input", {"input_required": True}, False),
            ("narrowed input", {"input_type": "integer"}, False),
            ("scope changed", {"scopes": ["read", "write"]}, False),
            ("base prefix moved", {"servers": [{"url": "/different/v1"}]}, False),
            ("removed optional output", {"output": {}}, False),
            ("response representation replaced", {"media_type": "application/problem+json"}, False),
            ("new optional output", {"output": {"color": {"type": "string"}, "name": {"type": "string"}}}, True),
        ]
        with TemporaryDirectory() as temp:
            base = Path(temp, "base.json")
            revision = Path(temp, "revision.json")
            base.write_text(json.dumps(spec()), encoding="utf-8")
            for name, replacement, passes in cases:
                with self.subTest(name=name):
                    revision.write_text(json.dumps(spec(**replacement)), encoding="utf-8")
                    self.assertEqual(gate.compatible(str(base), str(revision)), passes)

    def test_existing_operations_keep_their_inherited_or_explicit_urls(self) -> None:
        original = [{"url": "/spools/v1"}]
        other = [{"url": "/different/v1"}]
        cases: list[tuple[dict[str, object], dict[str, object], bool]] = [
            ({}, {"path_servers": other}, False),
            ({}, {"operation_servers": other}, False),
            ({"path_servers": other}, {"operation_servers": other}, True),
            ({"path_servers": other}, {}, False),
            ({"operation_servers": original}, {"servers": other, "operation_servers": original}, True),
            ({}, {"operation_servers": other + original}, True),
            ({}, {"path_servers": []}, True),
        ]
        with TemporaryDirectory() as temp:
            base = Path(temp, "base.json")
            revision = Path(temp, "revision.json")
            for before, after, expected in cases:
                with self.subTest(before=before, after=after):
                    base.write_text(json.dumps(spec(**before)), encoding="utf-8")
                    revision.write_text(json.dumps(spec(**after)), encoding="utf-8")
                    self.assertEqual(gate.compatible(str(base), str(revision)), expected)


def spec(**overrides: object) -> dict[str, object]:
    """A small OpenAPI 3.1 document with scoped inputs and a response."""
    media_type = str(overrides.get("media_type", "application/json"))
    operation: dict[str, object] = {
        "security": [{"client": overrides.get("scopes", ["read"])}],
        "parameters": [
            {
                "in": "query",
                "name": "amount",
                "required": overrides.get("input_required", False),
                "schema": {"type": overrides.get("input_type", "number")},
            }
        ],
        "responses": {
            "200": {
                "description": "OK",
                "content": {
                    media_type: {
                        "schema": {
                            "type": "object",
                            "properties": overrides.get("output", {"color": {"type": "string"}}),
                        }
                    }
                },
            }
        },
    }
    if "operation_servers" in overrides:
        operation["servers"] = overrides["operation_servers"]
    path_item: dict[str, object] = {"get": operation}
    if "path_servers" in overrides:
        path_item["servers"] = overrides["path_servers"]
    return {
        "openapi": "3.1.0",
        "info": {"title": "Test", "version": "1.0.0"},
        "servers": overrides.get("servers", [{"url": "/spools/v1"}]),
        "paths": overrides.get("paths", {"/one": path_item}),
        "components": {
            "securitySchemes": {
                "client": {
                    "type": "oauth2",
                    "flows": {
                        "clientCredentials": {
                            "tokenUrl": "/spools/v1/token",
                            "scopes": {"read": "Read a spool", "write": "Write a spool"},
                        }
                    },
                }
            }
        },
    }
