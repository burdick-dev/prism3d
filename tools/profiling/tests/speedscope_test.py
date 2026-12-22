import unittest

from tools.profiling.speedscope import FoldedProfileError, speedscope


class Speedscope(unittest.TestCase):
    def test_frames_root_to_leaf_stacks_and_sample_counts_are_kept(self) -> None:
        check = "filament::check (/path with spaces/crates/filament/src/lib.rs:10)"
        profile = speedscope([f"[unknown];{check} 3\n", "\n", f"[unknown];{check};sqlite3_open 7\n"], "a workload")
        self.assertEqual(
            profile["shared"]["frames"],
            [
                {"name": "[unknown]"},
                {"name": "filament::check", "file": "/path with spaces/crates/filament/src/lib.rs", "line": 10},
                {"name": "sqlite3_open"},
            ],
        )
        self.assertEqual(
            profile["profiles"],
            [
                {
                    "type": "sampled",
                    "name": "a workload",
                    "unit": "none",
                    "startValue": 0,
                    "endValue": 10,
                    "samples": [[0, 1], [0, 1, 2]],
                    "weights": [3, 7],
                }
            ],
        )

    def test_an_empty_profile_is_refused(self) -> None:
        with self.assertRaises(FoldedProfileError) as raised:
            speedscope(["", "  \n"], "a workload")
        self.assertIsNone(raised.exception.line_number)

    def test_a_line_without_a_positive_sample_count_is_refused_by_number(self) -> None:
        for bad in ("frame;leaf not-a-count\n", "frame;leaf 0\n", "frame\n"):
            with self.subTest(line=bad), self.assertRaises(FoldedProfileError) as raised:
                speedscope(["root;leaf 2\n", bad], "a workload")
            self.assertEqual(raised.exception.line_number, 2)
