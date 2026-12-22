import unittest
from pathlib import Path

from tools.packaging.checks import Problem
from tools.packaging.health_telemetry import (
    PROBED,
    Images,
    Received,
    Rule,
    check_default,
    check_overlay,
    check_received,
    complete,
    fixtures,
    images,
    received,
)
from tools.packaging.tests.mutate import changed, without
from tools.process import ToolError


def overlay() -> dict[str, object]:
    probed = {"networks": {"default": None, "health": None}}
    return {
        "services": {
            "telemetry": {"image": "collector:1", "networks": {"health": None}},
            "prism3d": probed,
            "filament": probed,
            "proxy": {**probed, "image": "caddy:2"},
            "postgres": {"networks": {"database": None}},
        }
    }


class TelemetryCompose(unittest.TestCase):
    def test_telemetry_is_off_until_its_overlay_is_added(self) -> None:
        self.assertEqual(check_default({"services": {"proxy": {}}}), [])
        self.assertEqual(check_default({"services": {"telemetry": {}}}), [Problem(Rule.ON_BY_DEFAULT)])

    def test_the_overlay_keeps_the_collector_private_beside_what_it_probes(self) -> None:
        self.assertEqual(check_overlay(overlay()), [])

    def test_each_way_the_collector_could_be_exposed_is_named(self) -> None:
        valid = overlay()
        cases: list[tuple[Rule, object]] = [
            (Rule.PUBLISHED_PORT, changed(valid, "services", "telemetry", "ports", to=[{"published": "4318"}])),
            (Rule.COLLECTOR_NETWORK, changed(valid, "services", "telemetry", "networks", "default", to=None)),
            (Rule.HEALTH_NETWORK, changed(valid, "services", "postgres", "networks", "health", to=None)),
            (Rule.HEALTH_NETWORK, without(valid, "services", "filament", "networks", "health")),
        ]
        for rule, config in cases:
            with self.subTest(rule=rule):
                self.assertEqual(check_overlay(config), [Problem(rule)])

    def test_the_fixtures_use_the_package_images(self) -> None:
        self.assertEqual(images(overlay()), Images(collector="collector:1", proxy="caddy:2"))
        with self.assertRaises(ToolError):
            images(without(overlay(), "services", "telemetry", "image"))

    def test_the_stand_ins_answer_for_all_three_services_and_share_only_the_public_certificate(self) -> None:
        compose = fixtures(Images("collector:1", "caddy:2"), Path("/f/cert"), Path("/f/key"), "501:20")
        services = compose["services"]
        assert isinstance(services, dict)
        self.assertEqual(compose["networks"], {"health": {"internal": True}})
        self.assertEqual(services["probes"]["networks"], {"health": {"aliases": ["prism3d", "filament", "proxy"]}})
        self.assertEqual(services["probes"]["image"], "caddy:2")
        self.assertEqual(services["telemetry"]["volumes"], ["/f/cert:/cert:ro"])
        self.assertEqual(services["sink"]["volumes"], ["/f/cert:/cert:ro", "/f/key:/key:ro"])
        self.assertEqual(services["sink"]["user"], "501:20")


def report(address: str) -> str:
    return (
        f"     -> http.url: Str(http://{address})\n"
        "     -> http.status_code: Int(503)\n"
        "Name: httpcheck.status\n"
        "Name: httpcheck.duration\n"
    )


EVERYTHING = Received(failures=3, addresses=frozenset(PROBED), status=True, duration=True, private=False)


class ReceivedMetrics(unittest.TestCase):
    def test_the_receiver_log_is_read_as_what_the_collector_sent(self) -> None:
        self.assertEqual(received("".join(report(address) for address in PROBED)), EVERYTHING)

    def test_the_check_waits_until_all_three_failures_have_arrived(self) -> None:
        early = received(report(PROBED[0]) + report(PROBED[1]))
        self.assertEqual(early.failures, 2)
        self.assertFalse(complete(early))
        self.assertTrue(complete(EVERYTHING))

    def test_a_response_body_header_or_raw_error_in_the_metrics_is_seen(self) -> None:
        for detail in ("private-body", "X-Private: private-header", "error.message: Str(dial tcp)"):
            with self.subTest(detail=detail):
                self.assertTrue(received(report(PROBED[0]) + detail).private)

    def test_complete_metrics_with_nothing_private_have_no_problem(self) -> None:
        self.assertEqual(check_received(EVERYTHING), [])

    def test_each_gap_or_leak_in_the_metrics_is_named(self) -> None:
        missing = frozenset(PROBED[1:])
        cases = [
            (Problem(Rule.NOT_PROBED, PROBED[0]), Received(3, missing, True, True, False)),
            (Problem(Rule.NO_STATUS), Received(3, frozenset(PROBED), False, True, False)),
            (Problem(Rule.NO_DURATION), Received(3, frozenset(PROBED), True, False, False)),
            (Problem(Rule.PRIVATE_DETAIL), Received(3, frozenset(PROBED), True, True, True)),
        ]
        for problem, seen in cases:
            with self.subTest(problem=problem):
                self.assertEqual(check_received(seen), [problem])


if __name__ == "__main__":
    unittest.main()
