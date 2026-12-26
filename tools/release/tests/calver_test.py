import unittest

from tools.release import calver


class Proposals(unittest.TestCase):
    def test_only_canonical_calendar_tag_names_reserve_versions(self) -> None:
        tags = [
            "v0.1.0-alpha.1",
            "2027.1.3",
            "refs/tags/v2027.1.4",
            "v2027.01.5",
            "v2027.1.06",
            "v2027.1.7-alpha.0",
            "v2027.1.8-alpha.01",
            "v2027.1.9-stable.1",
            "v2027.1.10-rc.1+build",
            "v2027.1.11-alpha." + "1" * 128,
        ]
        self.assertEqual(calver.propose(tags, "2027.1", "alpha"), "2027.1.0-alpha.1")

    def test_new_month_and_year_start_at_revision_zero(self) -> None:
        self.assertEqual(calver.propose([], "2026.9", "stable"), "2026.9.0")
        self.assertEqual(calver.propose(["v2026.9.10"], "2026.10", "stable"), "2026.10.0")
        self.assertEqual(calver.propose(["v2026.12.2-rc.4"], "2027.1", "rc"), "2027.1.0-rc.1")

    def test_counter_follows_the_numeric_maximum_on_the_latest_line(self) -> None:
        tags = ["v2027.1.10-alpha.10", "v2027.1.9-alpha.20", "v2027.1.10-alpha.9"]
        self.assertEqual(calver.propose(iter(tags), "2027.1", "alpha"), "2027.1.10-alpha.11")

    def test_each_stage_starts_its_own_counter_until_stable(self) -> None:
        tags: list[str] = []
        for channel, version in (
            ("dev", "2027.1.0-dev.1"),
            ("alpha", "2027.1.0-alpha.1"),
            ("beta", "2027.1.0-beta.1"),
            ("rc", "2027.1.0-rc.1"),
            ("stable", "2027.1.0"),
            ("stable", "2027.1.1"),
        ):
            with self.subTest(version=version):
                self.assertEqual(calver.propose(tags, "2027.1", channel), version)
            tags.append(f"v{version}")

    def test_maintenance_can_take_a_pending_revision_but_the_candidate_must_replan(self) -> None:
        tags = ["v2027.1.0", "v2027.1.1-rc.3"]
        self.assertEqual(calver.propose(tags, "2027.1", "stable", 1), "2027.1.1")
        tags.append("v2027.1.1")
        with self.assertRaises(calver.VersionError) as refused:
            calver.propose(tags, "2027.1", "rc", 1)
        self.assertEqual(refused.exception.reason, calver.Reason.WOULD_MOVE_BACK)
        self.assertEqual(calver.propose(tags, "2027.1", "rc"), "2027.1.2-rc.1")

    def test_explicit_maintenance_can_precede_a_later_pending_line(self) -> None:
        tags = ["v2027.1.0", "v2027.1.2-beta.1"]
        self.assertEqual(calver.propose(tags, "2027.1", "stable", 1), "2027.1.1")
        self.assertEqual(calver.propose(tags, "2027.1", "alpha"), "2027.1.3-alpha.1")

    def test_no_channel_rollback_demotion_or_reuse_of_a_stable_tag(self) -> None:
        tags = ["v2026.12.0", "v2027.1.2-alpha.1", "v2027.1.2-beta.1"]
        for month, channel, revision in (
            ("2026.12", "stable", 0),
            ("2026.9", "stable", None),
            ("2026.12", "beta", None),
            ("2027.1", "beta", 1),
            ("2027.1", "alpha", 2),
        ):
            with (
                self.subTest(month=month, channel=channel, revision=revision),
                self.assertRaises(calver.VersionError) as refused,
            ):
                calver.propose(tags, month, channel, revision)
            self.assertEqual(refused.exception.reason, calver.Reason.WOULD_MOVE_BACK)

    def test_invalid_requests_are_refused(self) -> None:
        for month in ("2027.0", "2027.01", "2027.13", "027.1", "0000.1", "2027.1.0", "2027.1\n"):
            with self.subTest(month=month), self.assertRaises(calver.VersionError) as refused:
                calver.propose([], month, "alpha")
            self.assertEqual(refused.exception.reason, calver.Reason.BAD_MONTH)
        with self.assertRaises(calver.VersionError) as refused:
            calver.propose([], "2027.1", "preview")
        self.assertEqual(refused.exception.reason, calver.Reason.BAD_CHANNEL)
        for revision in (-1, True, 10**5000):
            with self.assertRaises(calver.VersionError) as refused:
                calver.propose([], "2027.1", "alpha", revision)
            self.assertEqual(refused.exception.reason, calver.Reason.BAD_REVISION)

    def test_counter_growth_cannot_exceed_the_tag_length_limit(self) -> None:
        version = "2027.1.0-alpha." + "9" * 112
        self.assertEqual(calver.alpha_key(version), (2027, 1, 0, 10**112 - 1))
        self.assertIsNone(calver.alpha_key(version + "9"))
        with self.assertRaises(calver.VersionError) as refused:
            calver.propose([f"v{version}"], "2027.1", "alpha")
        self.assertEqual(refused.exception.reason, calver.Reason.TOO_LONG)

    def test_only_bare_alpha_versions_are_eligible_for_publication(self) -> None:
        self.assertEqual(calver.alpha_key("2027.1.3-alpha.10"), (2027, 1, 3, 10))
        for version in ("v2027.1.3-alpha.10", "2027.1.3-dev.1", "2027.1.3-beta.1", "2027.1.3-rc.1", "2027.1.3"):
            with self.subTest(version=version):
                self.assertIsNone(calver.alpha_key(version))
