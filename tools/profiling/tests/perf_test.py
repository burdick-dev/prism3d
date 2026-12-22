import json
import unittest
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.profiling.perf import Published, UnresolvedSourceError, fold, publish, summarize
from tools.profiling.speedscope import FoldedProfileError

SAMPLE = [
    "filament-servic 123\n",
    "\t100 filament::catalog::open\n",
    "  /repo/crates/filament/src/catalog.rs:30\n",
    "\t200 filament::check\n",
    "  /repo/crates/filament/src/lib.rs:10 (inlined)\n",
    "\t300 main\n",
    "\n",
]


class Fold(unittest.TestCase):
    def test_a_sample_becomes_one_root_first_stack_with_source_positions(self) -> None:
        self.assertEqual(
            fold(SAMPLE),
            Counter(
                {
                    "main;filament::check (/repo/crates/filament/src/lib.rs:10);"
                    "filament::catalog::open (/repo/crates/filament/src/catalog.rs:30)": 1
                }
            ),
        )

    def test_identical_stacks_are_counted_together_and_a_last_sample_needs_no_blank_line(self) -> None:
        once = ["filament-service 9\n", "\t100 leaf\n", "\t200 root\n"]
        self.assertEqual(fold([*once, "\n", *once]), Counter({"root;leaf": 2}))

    def test_samples_from_another_command_are_left_out(self) -> None:
        shell = ["bash 77\n", "\t100 execute_command\n", "\n"]
        self.assertEqual(fold([*shell, "filament-servic 9\n", "\t100 leaf\n", "\n"]), Counter({"leaf": 1}))

    def test_an_unresolved_source_line_and_a_line_before_any_frame_are_ignored(self) -> None:
        lines = ["filament-servic 9\n", "  /repo/src/orphan.rs:1\n", "\t100 leaf\n", "  ??:0\n", "\n"]
        self.assertEqual(fold(lines), Counter({"leaf": 1}))

    def test_a_semicolon_inside_a_symbol_cannot_split_the_frame(self) -> None:
        self.assertEqual(fold(["filament-servic 9\n", "\t100 <[u8; 4]>::len\n", "\n"]), Counter({"<[u8, 4]>::len": 1}))


class Diagnostics(unittest.TestCase):
    def test_only_repeated_first_record_warnings_for_the_same_file_are_grouped(self) -> None:
        first = "addr2line /root/.debug/.build-id/{}/elf: could not read first record"
        other = "addr2line /root/.debug/.build-id/aa/elf: could not read delimiter record"
        lines = [
            first.format("aa"),
            "perf: another diagnostic",
            first.format("bb"),
            first.format("aa"),
            first.format("aa"),
            other,
        ]
        self.assertEqual(
            summarize(lines),
            ["perf: another diagnostic", other, first.format("aa") + " (3 occurrences)", first.format("bb")],
        )


class Publish(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.folded = self.directory / "profile.tmp"

    def test_a_profile_with_no_filament_source_is_refused_and_nothing_is_published(self) -> None:
        self.folded.write_text("main;sqlite3_open 4\n")
        with self.assertRaises(UnresolvedSourceError):
            publish(self.folded, self.directory, "collapsed")
        self.assertEqual([path.name for path in self.directory.iterdir()], ["profile.tmp"])

    def test_the_collapsed_profile_is_published_with_its_sample_total(self) -> None:
        text = "main;open (/repo/crates/filament/src/catalog.rs:30) 3\nmain;close 4\n"
        self.folded.write_text(text)
        published = publish(self.folded, self.directory, "collapsed")
        self.assertEqual(published, Published(self.directory / "filament-catalog.collapsed", "collapsed", 7))
        self.assertEqual(published.path.read_text(), text)

    def test_speedscope_is_encoded_from_the_same_stacks(self) -> None:
        self.folded.write_text("main;open (/repo/crates/filament/src/catalog.rs:30) 3\n")
        published = publish(self.folded, self.directory, "speedscope")
        self.assertEqual(published, Published(self.directory / "filament-catalog.speedscope.json", "speedscope", 3))
        profile = json.loads(published.path.read_text())
        self.assertEqual(profile["profiles"][0]["weights"], [3])
        self.assertEqual(profile["profiles"][0]["name"], "filament-service check-catalog")

    def test_a_line_without_a_positive_count_is_refused_in_either_format_and_nothing_is_published(self) -> None:
        self.folded.write_text("main;open (/repo/crates/filament/src/catalog.rs:30) 3\nmain;close -1\n")
        for profile_format in ("collapsed", "speedscope"):
            with self.subTest(profile_format=profile_format), self.assertRaises(FoldedProfileError) as refused:
                publish(self.folded, self.directory, profile_format)
            self.assertEqual(refused.exception.line_number, 2)
        self.assertEqual([path.name for path in self.directory.iterdir()], ["profile.tmp"])
