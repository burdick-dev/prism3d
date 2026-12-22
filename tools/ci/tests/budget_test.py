import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.budget import BudgetFormatError, Finding, Kind, check, compare, lowered, parse, render


def limit(rule: str, path: str) -> int:
    """Allow 400 lines per file and no unwraps, as the real limits do."""
    del path
    return 400 if rule == "lines" else 0


class Compare(unittest.TestCase):
    def test_a_file_within_the_limit_needs_no_entry(self) -> None:
        self.assertEqual(compare({("lines", "a.rs"): 400, ("unwrap", "a.rs"): 0}, {}, limit), [])

    def test_a_file_over_the_limit_with_no_entry_fails(self) -> None:
        self.assertEqual(
            compare({("unwrap", "a.rs"): 1}, {}, limit),
            [Finding(Kind.OVER_LIMIT, "unwrap", "a.rs", count=1, limit=0)],
        )

    def test_a_file_at_its_entry_passes(self) -> None:
        self.assertEqual(compare({("unwrap", "a.rs"): 3}, {("unwrap", "a.rs"): 3}, limit), [])

    def test_a_file_above_its_entry_fails(self) -> None:
        self.assertEqual(
            compare({("unwrap", "a.rs"): 4}, {("unwrap", "a.rs"): 3}, limit),
            [Finding(Kind.GREW, "unwrap", "a.rs", count=4, limit=0, allowed=3)],
        )

    def test_a_file_below_its_entry_fails_until_the_entry_is_lowered(self) -> None:
        self.assertEqual(
            compare({("unwrap", "a.rs"): 2}, {("unwrap", "a.rs"): 3}, limit),
            [Finding(Kind.SHRANK, "unwrap", "a.rs", count=2, limit=0, allowed=3)],
        )

    def test_an_entry_for_a_file_back_within_the_limit_must_be_removed(self) -> None:
        self.assertEqual(
            compare({("lines", "a.rs"): 400}, {("lines", "a.rs"): 450}, limit),
            [Finding(Kind.CLEARED, "lines", "a.rs", count=400, limit=400, allowed=450)],
        )

    def test_an_entry_for_a_file_that_no_longer_exists_must_be_removed(self) -> None:
        self.assertEqual(
            compare({}, {("unwrap", "gone.rs"): 3}, limit),
            [Finding(Kind.CLEARED, "unwrap", "gone.rs", count=0, limit=0, allowed=3)],
        )

    def test_one_rule_cannot_spend_another_rules_entry(self) -> None:
        self.assertEqual(
            compare({("unwrap", "a.rs"): 1}, {("lines", "a.rs"): 450}, limit),
            [
                Finding(Kind.CLEARED, "lines", "a.rs", count=0, limit=400, allowed=450),
                Finding(Kind.OVER_LIMIT, "unwrap", "a.rs", count=1, limit=0),
            ],
        )


class Update(unittest.TestCase):
    def test_update_lowers_and_removes_entries_but_never_raises_or_adds_one(self) -> None:
        budget = {("unwrap", "shrank.rs"): 5, ("unwrap", "cleared.rs"): 2, ("unwrap", "grew.rs"): 1}
        counts = {("unwrap", "shrank.rs"): 4, ("unwrap", "grew.rs"): 9, ("unwrap", "new.rs"): 1}
        self.assertEqual(
            lowered(budget, compare(counts, budget, limit)),
            {("unwrap", "shrank.rs"): 4, ("unwrap", "grew.rs"): 1},
        )


class BudgetFile(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "ratchet.txt"

    def test_entries_survive_being_written_and_read_back(self) -> None:
        entries = {("unwrap", "b.rs"): 2, ("lines", "a.css"): 338}
        self.assertEqual(parse(render(entries)), entries)

    def test_a_malformed_or_repeated_line_is_refused_with_its_line_number(self) -> None:
        for text, line in [
            ("unwrap a.rs\n", 1),
            ("# note\nunwrap a.rs many\n", 2),
            ("unwrap a.rs 1\nunwrap a.rs 2\n", 2),
        ]:
            with self.subTest(text=text), self.assertRaises(BudgetFormatError) as raised:
                parse(text)
            self.assertEqual(raised.exception.line_number, line)

    def test_updating_one_group_keeps_the_other_groups_entries(self) -> None:
        self.path.write_text(render({("lines", "a.css"): 338, ("unwrap", "a.rs"): 5}))
        remaining = check(self.path, frozenset({"unwrap"}), {("unwrap", "a.rs"): 3}, limit, update=True)
        self.assertEqual(remaining, [])
        self.assertEqual(parse(self.path.read_text()), {("lines", "a.css"): 338, ("unwrap", "a.rs"): 3})

    def test_updating_leaves_growth_failing_and_the_file_unchanged(self) -> None:
        before = render({("unwrap", "a.rs"): 1})
        self.path.write_text(before)
        remaining = check(self.path, frozenset({"unwrap"}), {("unwrap", "a.rs"): 2}, limit, update=True)
        self.assertEqual(remaining, [Finding(Kind.GREW, "unwrap", "a.rs", count=2, limit=0, allowed=1)])
        self.assertEqual(self.path.read_text(), before)

    def test_without_update_a_stale_entry_fails_and_the_file_is_not_rewritten(self) -> None:
        before = render({("unwrap", "a.rs"): 5})
        self.path.write_text(before)
        remaining = check(self.path, frozenset({"unwrap"}), {("unwrap", "a.rs"): 3}, limit, update=False)
        self.assertEqual(remaining, [Finding(Kind.SHRANK, "unwrap", "a.rs", count=3, limit=0, allowed=5)])
        self.assertEqual(self.path.read_text(), before)
