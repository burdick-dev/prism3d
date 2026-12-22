import unittest

from tools.packaging.checks import Problem
from tools.packaging.helm_sandbox import Images, Rule, check_images, check_schema, images, platform, values
from tools.process import ToolError

LOCAL = Images("prism3d:alpha", "filament:alpha", "projects:alpha")


class Arguments(unittest.TestCase):
    def test_a_cluster_is_created_only_when_asked_with_all_three_images(self) -> None:
        self.assertEqual(images(["--create-kind", "prism3d:alpha", "filament:alpha", "projects:alpha"]), LOCAL)

    def test_anything_else_is_a_usage_error(self) -> None:
        for argv in ([], ["prism3d:alpha", "filament:alpha", "projects:alpha"], ["--create-kind", "prism3d:alpha"]):
            with self.subTest(argv=argv), self.assertRaises(ValueError):
                images(argv)

    def test_explicit_local_tags_are_accepted(self) -> None:
        self.assertEqual(check_images(LOCAL), [])

    def test_latest_empty_and_untagged_images_are_refused_by_name(self) -> None:
        self.assertEqual(
            check_images(Images("prism3d:latest", "filament:", "projects")),
            [
                Problem(Rule.NOT_EXPLICIT, "prism3d:latest"),
                Problem(Rule.NOT_EXPLICIT, "filament:"),
                Problem(Rule.MISSING_TAG, "projects"),
            ],
        )
        self.assertEqual(check_images(Images("", "filament:alpha", "projects:alpha")), [Problem(Rule.NOT_EXPLICIT, "")])

    def test_a_registry_port_is_not_a_tag(self) -> None:
        local = "localhost:5000/"
        self.assertEqual(
            check_images(Images(local + "prism3d", local + "filament:alpha", local + "projects:latest")),
            [Problem(Rule.MISSING_TAG, local + "prism3d"), Problem(Rule.NOT_EXPLICIT, local + "projects:latest")],
        )

    def test_only_the_local_architecture_is_imported(self) -> None:
        self.assertEqual(platform("aarch64"), "linux/arm64")
        self.assertEqual(platform("arm64"), "linux/arm64")
        self.assertEqual(platform("x86_64"), "linux/amd64")
        with self.assertRaises(ToolError):
            platform("riscv64")


class Install(unittest.TestCase):
    def test_the_workshop_is_installed_with_all_three_images_and_its_own_storage_key(self) -> None:
        self.assertEqual(
            values("prism3d", LOCAL),
            "existingSecret=original,settingsKeySecret=settings,publicUrl=https://prism3d.example.org,"
            "image=prism3d:alpha,filamentImage=filament:alpha,projects.image=projects:alpha,"
            "projects.settingsKeySecret=storage",
        )

    def test_standalone_filament_is_installed_with_only_its_image(self) -> None:
        self.assertEqual(
            values("filament", LOCAL),
            "existingSecret=original,settingsKeySecret=settings,publicUrl=https://filament.example.org,image=filament:alpha",
        )

    def test_each_product_has_only_its_own_tables_after_install(self) -> None:
        self.assertEqual(check_schema("prism3d", "t|t\n"), [])
        self.assertEqual(check_schema("filament", "f|f\n"), [])
        self.assertEqual(check_schema("filament", "t|t\n"), [Problem(Rule.SCHEMA, "filament")])
        self.assertEqual(check_schema("prism3d", "t|f\n"), [Problem(Rule.SCHEMA, "prism3d")])


if __name__ == "__main__":
    unittest.main()
