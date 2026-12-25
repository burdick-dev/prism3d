import json
import unittest
import xml.etree.ElementTree as ET
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from contextlib import nullcontext
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

from tools.process import ToolError
from tools.profiling import nextest as experiment
from tools.profiling import nextest_resources as resources
from tools.profiling.nextest_resources import MAX_LIVE, MAX_STARTS, Containers, Sample, observe
from tools.profiling.nextest_results import (
    Inventory,
    cargo_list,
    cargo_results,
    diagnostics,
    nextest_results,
    write_junit,
)


class Results(unittest.TestCase):
    def test_only_tracked_locations_and_failure_categories_escape_the_log(self) -> None:
        log = (
            "thread 'private' panicked at src/tests.rs:31:9:\nassertion failed: private\n"
            "thread 'private' panicked at /private/secret.rs:13:7: private\n"
        )
        self.assertEqual(
            diagnostics(log, {"src/tests.rs"}),
            [{"category": "assertion", "site": "src/tests.rs:31:9"}, {"category": "panic", "site": "external:13:7"}],
        )

    def test_discovery_matches_the_exact_case_across_binaries(self) -> None:
        root = Path.cwd()
        plan = Inventory({root / "a": "lib", root / "b": "lib::b"}, {})
        listing = "Running tests/a.rs (a)\nsame: test\nRunning tests/b.rs (b)\nsame: test\n"
        self.assertEqual(cargo_list(listing, plan, root), {("lib", "same"), ("lib::b", "same")})
        with self.assertRaises(ToolError):
            cargo_list(listing + listing, plan, root)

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
                sample = Sample(code, 0.5, 100, Counter(postgres=1), 1, [0.1], valid_lifecycle=True)
                log = f"     Running unittests src/lib.rs (a)\ntest {name} ... ok"
                with patch.object(experiment, "measure", return_value=(sample, log)):
                    self.assertEqual(experiment.execute(build, "cargo", "job", case, case), passed)
                self.assertEqual(
                    ET.parse(case / "junit.xml").getroot().attrib["tests"], "1" if name == "expected" else "0"
                )


class Resources(unittest.TestCase):
    def test_only_the_shared_storage_sample_combines_both_job_environments(self) -> None:
        for shared, rustfs, expected in (
            (False, True, {"control": "both"}),
            (True, False, {"pg": "job"}),
            (True, True, {"pg": "job", "fs": "job"}),
        ):
            with (
                patch.object(resources, "job_postgres", return_value=nullcontext({"pg": "job"})),
                patch.object(resources, "job_rustfs", return_value=nullcontext({"fs": "job"})),
                patch.object(resources, "fallback_control", return_value=nullcontext({"control": "both"})),
                patch.object(resources, "pressure", return_value=0),
                patch.object(resources, "supervise", return_value=128),
                patch("tools.profiling.nextest_resources.subprocess.Popen") as child,
            ):
                child.return_value.__enter__.return_value.returncode = 101
                sample, _ = resources.run_sample(["cargo"], {}, shared, rustfs, Mock())
                self.assertEqual(child.call_args.kwargs["env"], expected)
                self.assertEqual(sample.code, 101)

    def test_probe_children_borrow_both_servers_and_neither_can_be_orphaned(self) -> None:
        counts = Containers()
        for service in ("postgres", "rustfs"):
            counts.record("start", service, service)
            counts.record("die", service, service)
            self.assertFalse(counts.valid(True, True, True))
            counts.record("destroy", service, service)
        self.assertTrue(counts.valid(False, True, True))
        self.assertTrue(counts.valid(True, True, True))
        for action in ("start", "die", "destroy"):
            counts.record(action, "extra", "postgres")
        self.assertFalse(counts.valid(True, True, False))
        self.assertFalse(counts.valid(False, True, True))
        self.assertTrue(counts.valid(False, True, False))

    def test_counts_container_overlap_not_just_cumulative_starts(self) -> None:
        counts = Containers()
        stream = [
            json.dumps({"Action": event, "Actor": {"ID": name, "Attributes": {"prism3d.test-rustfs": "nonce"}}})
            for event, name in (("start", "x"), ("start", "y"), ("die", "x"), ("start", "z"))
        ]
        with ThreadPoolExecutor() as pool:
            observe(stream, counts, pool)
        self.assertEqual((counts.starts, counts.peak, counts.live), ({"rustfs": 3}, 2, {"y", "z"}))

    def test_both_runaway_starts_and_too_many_live_containers_stop_the_run(self) -> None:
        for counts in (
            Containers(starts=Counter(postgres=MAX_STARTS)),
            Containers(live={str(i) for i in range(MAX_LIVE)}),
        ):
            with self.assertRaises(ToolError):
                counts.record("start", "new", "postgres")
