import unittest

from tools.packaging.checks import Problem
from tools.packaging.project_storage import Rule, check_compose
from tools.packaging.tests.mutate import changed


def compose(*, s3: bool = False) -> dict[str, object]:
    env = {"PROJECT_STORAGE_DATA_DIR": "/var/lib/project-storage"}
    mounts = [{"type": "volume", "source": "projects_storage", "target": "/var/lib/project-storage"}]
    secrets = {"project_s3_key": "key", "project_s3_slots": "slots.json"} if s3 else {}
    if s3:
        env["PROJECT_STORAGE_S3_DIR"] = "/run/project-storage-s3"
    return {
        "services": {
            "projects": {
                "container_name": "project-storage-check-projects-1",
                "scale": 1,
                "environment": env,
                "volumes": mounts,
                "secrets": [
                    {"source": key, "target": f"/run/project-storage-s3/{filename}"}
                    for key, filename in secrets.items()
                ],
            },
            "proxy": {},
        },
        "volumes": {"projects_storage": {"name": "project-storage-check_projects_storage"}},
        "secrets": {key: {"file": f"/disposable/s3-slots/{filename}"} for key, filename in secrets.items()},
    }


class ManagedStorage(unittest.TestCase):
    def test_default_release_owns_one_private_persistent_volume_and_no_s3(self) -> None:
        self.assertEqual(check_compose(compose()), [])

    def test_another_service_cannot_share_the_storage_volume(self) -> None:
        config = changed(
            compose(), "services", "proxy", "volumes", to=[{"type": "volume", "source": "projects_storage"}]
        )
        self.assertEqual(check_compose(config), [Problem(Rule.LOCAL_DISK)])

    def test_s3_is_optional_and_only_projects_gets_its_secrets(self) -> None:
        config = compose(s3=True)
        self.assertEqual(check_compose(config, optional_s3=True), [])
        self.assertEqual(check_compose(config), [Problem(Rule.S3_SECRET)])
        leaked = changed(
            config, "services", "proxy", "secrets", to=[{"source": "project_s3_key", "target": "/run/leaked"}]
        )
        self.assertEqual(check_compose(leaked, optional_s3=True), [Problem(Rule.S3_SECRET)])


if __name__ == "__main__":
    unittest.main()
