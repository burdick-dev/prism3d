import json
import unittest
import xml.etree.ElementTree as ET
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.process import ToolError
from tools.profiling import nextest as experiment
from tools.profiling.nextest_resources import MAX_LIVE, MAX_STARTS, Containers, Sample, observe
from tools.profiling.nextest_results import Inventory, cargo_results, nextest_results, write_junit


class Results(unittest.TestCase):
    def test_two_binaries_can_report_the_same_name_with_different_outcomes(self) -> None:
        root = Path.cwd()
        plan = Inventory({root / "a": "lib", root / "b": "lib::b"}, {})
        log = (
            "     Running unittests src/lib.rs (a)\ntest same ... ignored, pending\n"
            "     Running tests/b.rs (b)\ntest same ... FAILED\nfailures:\ntest from_stdout ... ok\n"
        )
        self.assertEqual(cargo_results(log, plan, root), {("lib", "same"): "ignored", ("lib::b", "same"): "FAILED"})
        with self.assertRaises(ToolError):
            cargo_results(log + log, plan, root)

    def test_failure_status_and_duration_survive_without_panic_or_captured_output(self) -> None:
        with TemporaryDirectory() as temp:
            path = Path(temp) / "junit.xml"
            path.write_text(
                '<testsuites><testsuite name="a"><testcase name="same" classname="a" time="0.352">'
                '<failure message="private"/><system-err>private</system-err></testcase></testsuite></testsuites>'
            )
            actual, times = nextest_results(path)
            self.assertEqual(actual, {("a", "same"): "FAILED"})
            self.assertEqual(times, {("a", "same"): 0.352})
            write_junit(path, actual, times)
            self.assertEqual(nextest_results(path), (actual, times))
            self.assertNotIn("private", path.read_text())

    def test_exit_status_and_identity_each_fail_the_sample_even_with_equal_counts(self) -> None:
        with TemporaryDirectory() as temp, patch.object(experiment, "coverage"):
            root = Path(temp)
            plan = Inventory({Path.cwd() / "a": "lib"}, {("lib", "expected"): "ok"})
            build = experiment.Build("shared", ["--tests"], plan, root, {})
            for index, (code, name, passed) in enumerate(
                ((101, "expected", False), (0, "other", False), (0, "expected", True))
            ):
                case = root / str(index)
                case.mkdir()
                sample = Sample(code, 0.5, 100, Counter(postgres=1), 1, [0.1])
                log = f"     Running unittests src/lib.rs (a)\ntest {name} ... ok"
                with patch.object(experiment, "measure", return_value=(sample, log)):
                    self.assertEqual(experiment.execute(build, "cargo", case, case), passed)
                self.assertEqual(ET.parse(case / "junit.xml").getroot().attrib["tests"], "1")


class Resources(unittest.TestCase):
    def test_counts_container_overlap_not_just_cumulative_starts(self) -> None:
        counts = Containers()
        stream = [
            json.dumps({"Action": event, "Actor": {"ID": name, "Attributes": {"image": "rustfs/rustfs"}}})
            for event, name in (("start", "x"), ("start", "y"), ("die", "x"), ("start", "z"))
        ]
        with ThreadPoolExecutor() as pool:
            observe(stream, counts, pool)
        self.assertEqual((counts.starts, counts.peak, counts.live), ({"other": 3}, 2, {"y", "z"}))

    def test_both_runaway_starts_and_too_many_live_containers_stop_the_run(self) -> None:
        for counts in (
            Containers(starts=Counter(postgres=MAX_STARTS)),
            Containers(live={str(i) for i in range(MAX_LIVE)}),
        ):
            with self.assertRaises(ToolError):
                counts.record("start", "new", "postgres")
