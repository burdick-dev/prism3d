import unittest
from enum import Enum

from tools.packaging.checks import Findings, Problem, accepted, at, documents, index, keys, require
from tools.process import ToolError


class Rule(Enum):
    REFUSED = "must be refused"


class ReadingParsedJson(unittest.TestCase):
    def test_a_missing_key_or_index_reads_as_nothing_instead_of_failing(self) -> None:
        data = {"services": {"proxy": {"ports": [{"target": 8080}]}}}
        self.assertEqual(at(data, "services", "proxy", "ports", 0, "target"), 8080)
        self.assertIsNone(at(data, "services", "missing", "ports"))
        self.assertIsNone(at(data, "services", "proxy", "ports", 1))
        self.assertIsNone(at(data, "services", "proxy", "ports", "target"))

    def test_keys_of_something_that_is_not_an_object_are_empty(self) -> None:
        self.assertEqual(keys({"b": 1, "a": 2}), ["a", "b"])
        self.assertEqual(keys(None), [])

    def test_a_list_is_indexed_by_one_field_of_its_items(self) -> None:
        self.assertEqual(index([{"name": "proxy", "image": "caddy"}]), {"proxy": {"name": "proxy", "image": "caddy"}})

    def test_a_multi_document_render_is_read_as_separate_manifests(self) -> None:
        self.assertEqual(
            documents('{"kind": "Service"}\n{"kind": "ConfigMap"}\n'), [{"kind": "Service"}, {"kind": "ConfigMap"}]
        )


class ReportingProblems(unittest.TestCase):
    def test_only_the_settings_that_rendered_are_reported(self) -> None:
        problems = accepted(["replicas=2", "mode=bundled"], lambda setting: setting == "replicas=2", Rule.REFUSED)
        self.assertEqual(problems, [Problem(Rule.REFUSED, "mode=bundled")])

    def test_a_rule_that_holds_is_not_a_problem(self) -> None:
        found = Findings()
        found.expect(Rule.REFUSED, True)
        found.expect(Rule.REFUSED, None, "proxy")
        self.assertEqual(found.problems, [Problem(Rule.REFUSED, "proxy")])

    def test_any_problem_stops_the_check_and_none_lets_it_continue(self) -> None:
        require("package", [])
        with self.assertRaises(ToolError):
            require("package", [Problem(Rule.REFUSED)])


if __name__ == "__main__":
    unittest.main()
