import unittest

from tools.packaging.catalog_override import pinned_reference, refused_by_name
from tools.process import ToolError

OTHER = "ghcr.io/example/filament-catalog:4"


class CatalogOverride(unittest.TestCase):
    def test_the_pinned_catalog_is_the_from_line_without_its_digest(self) -> None:
        pin = "# The catalog this image bundles.\nFROM ghcr.io/example/filament-catalog:19@sha256:0123abcd\n"
        self.assertEqual(pinned_reference(pin), "ghcr.io/example/filament-catalog:19")

    def test_a_pin_without_a_digest_stops_the_check(self) -> None:
        with self.assertRaises(ToolError):
            pinned_reference("FROM ghcr.io/example/filament-catalog:19\n")

    def test_the_build_must_refuse_the_named_catalog_for_its_schema_on_one_line(self) -> None:
        refused = f"#9 0.412 {OTHER} is a version 4 catalog; this Prism3D reads only version 5\n#9 ERROR\n"
        self.assertTrue(refused_by_name(refused, OTHER))

    def test_refusing_the_pinned_catalog_instead_does_not_count(self) -> None:
        pinned = (
            "#9 0.4 ghcr.io/example/filament-catalog:19 is a version 4 catalog; this Prism3D reads only version 5\n"
        )
        self.assertFalse(refused_by_name(pinned, OTHER))

    def test_a_failure_for_another_reason_does_not_count(self) -> None:
        split = f"#9 0.4 {OTHER} is unreachable\n#9 0.5 this Prism3D reads only version 5\n"
        self.assertFalse(refused_by_name(split, OTHER))


if __name__ == "__main__":
    unittest.main()
