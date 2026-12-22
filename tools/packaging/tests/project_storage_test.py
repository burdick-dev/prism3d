import unittest

from tools.packaging.checks import Problem
from tools.packaging.project_storage import (
    Fingerprint,
    Rule,
    State,
    check_failed_closed,
    check_retained,
    check_survivors,
    fingerprints,
    probe_override,
    state,
)

ACCESS = Fingerprint("aa11", "/run/project-storage/credentials/access-key")
SECRET = Fingerprint("bb22", "/run/project-storage/credentials/secret-key")
SETTINGS = [Fingerprint("cc33", "/run/project-settings/credentials/key")]
FAILED = State("exited", 1)


class StorageCredentials(unittest.TestCase):
    def test_a_checksum_listing_is_read_as_digest_and_path(self) -> None:
        listing = f"{ACCESS.digest}  {ACCESS.path}\n{SECRET.digest}  {SECRET.path}\n"
        self.assertEqual(fingerprints(listing), [ACCESS, SECRET])

    def test_a_container_state_is_read_as_status_and_exit_code(self) -> None:
        self.assertEqual(state("exited 1\n"), FAILED)
        self.assertEqual(state("running 0\n"), State("running", 0))

    def test_recreating_the_containers_keeps_both_storage_keys_and_the_settings_key(self) -> None:
        self.assertEqual(check_retained([ACCESS, SECRET], [ACCESS, SECRET], SETTINGS, SETTINGS), [])

    def test_a_regenerated_storage_or_settings_key_is_reported(self) -> None:
        regenerated = Fingerprint("ff99", SECRET.path)
        self.assertEqual(
            check_retained([ACCESS, SECRET], [ACCESS, regenerated], SETTINGS, SETTINGS),
            [Problem(Rule.CREDENTIALS_CHANGED)],
        )
        replaced = [Fingerprint("ee88", SETTINGS[0].path)]
        self.assertEqual(
            check_retained([ACCESS, SECRET], [ACCESS, SECRET], SETTINGS, replaced), [Problem(Rule.CREDENTIALS_CHANGED)]
        )

    def test_half_a_pair_stops_the_initializer_and_storage_with_the_reason(self) -> None:
        self.assertEqual(check_failed_closed(FAILED, FAILED, True), [])

    def test_an_initializer_that_accepts_half_a_pair_is_reported(self) -> None:
        self.assertEqual(
            check_failed_closed(State("exited", 0), FAILED, True), [Problem(Rule.INCOMPLETE_PAIR_ACCEPTED)]
        )

    def test_storage_that_starts_or_fails_without_the_reason_is_reported(self) -> None:
        self.assertEqual(check_failed_closed(FAILED, State("running", 0), True), [Problem(Rule.STORAGE_STARTED)])
        self.assertEqual(check_failed_closed(FAILED, FAILED, False), [Problem(Rule.STORAGE_STARTED)])

    def test_the_surviving_access_key_and_settings_key_are_the_originals(self) -> None:
        self.assertEqual(check_survivors([ACCESS, SECRET], [ACCESS], SETTINGS, SETTINGS), [])

    def test_a_replaced_survivor_is_reported(self) -> None:
        replaced = [Fingerprint("ff99", ACCESS.path)]
        self.assertEqual(check_survivors([ACCESS, SECRET], replaced, SETTINGS, SETTINGS), [Problem(Rule.KEY_REPLACED)])
        self.assertEqual(
            check_survivors([ACCESS, SECRET], [ACCESS], SETTINGS, [Fingerprint("ee88", SETTINGS[0].path)]),
            [Problem(Rule.KEY_REPLACED)],
        )

    def test_the_probe_runs_as_the_projects_user_and_neither_container_restarts(self) -> None:
        services = probe_override("storage:pinned")["services"]
        assert isinstance(services, dict)
        self.assertEqual(services["projects"]["image"], "storage:pinned")
        self.assertEqual(services["projects"]["user"], "10001:10001")
        self.assertEqual(services["projects"]["restart"], "no")
        self.assertEqual(services["rustfs"], {"restart": "no"})


if __name__ == "__main__":
    unittest.main()
