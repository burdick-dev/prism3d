import unittest

from tools.packaging.checks import Problem
from tools.packaging.project_search import Rule, check_boundary, probe_override
from tools.packaging.tests.mutate import changed


def compose() -> dict[str, object]:
    return {
        "services": {
            "searxng": {"networks": {"project_search": None}},
            "projects": {"networks": {"default": None, "project_storage": None}},
            "proxy": {"networks": {"default": None}, "ports": [{"published": "8080"}]},
            "project-storage-init": {},
        }
    }


class SearchBoundary(unittest.TestCase):
    def test_search_alone_on_its_network_with_no_port_has_no_problem(self) -> None:
        self.assertEqual(check_boundary(compose()), [])

    def test_a_published_search_port_is_reported(self) -> None:
        published = changed(compose(), "services", "searxng", "ports", to=[{"published": "8888"}])
        self.assertEqual(check_boundary(published), [Problem(Rule.PUBLISHED_PORT)])

    def test_each_service_sharing_a_network_with_search_is_reported_by_name(self) -> None:
        shared = changed(compose(), "services", "projects", "networks", "project_search", to=None)
        shared = changed(shared, "services", "proxy", "networks", "project_search", to=None)
        self.assertEqual(
            check_boundary(shared), [Problem(Rule.SHARED_NETWORK, "projects"), Problem(Rule.SHARED_NETWORK, "proxy")]
        )

    def test_the_probe_stands_in_for_projects_under_its_own_user_and_isolates_search(self) -> None:
        override = probe_override("storage:pinned")
        self.assertEqual(
            override["services"],
            {
                "projects": {
                    "image": "storage:pinned",
                    "user": "10001:999",
                    "entrypoint": ["sleep", "infinity"],
                    "healthcheck": {"disable": True},
                }
            },
        )
        self.assertEqual(override["networks"], {"project_search": {"internal": True}})


if __name__ == "__main__":
    unittest.main()
