import contextlib
import hashlib
import io
import json
import os
import tarfile
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any, ClassVar
from unittest.mock import patch

from tools import process
from tools.packaging.checks import at, by_kind, helm_template, index
from tools.process import ROOT
from tools.release import package_alpha, products
from tools.release.package_alpha import BUNDLES, PackagingError, Problem, Reason

VERSION = "2026.12.3-alpha.12"
IMAGE = "ghcr.io/prism3d-app/prism3d"
BUNDLE = Path("/bundle")


def yaml(path: Path) -> dict[str, Any]:
    """Read a YAML file as the JSON value yq makes of it."""
    value: dict[str, Any] = json.loads(process.output(["yq", "-o=json", ".", path]))
    return value


def digests(root: Path) -> dict[str, str]:
    inputs = [
        *root.glob("compose*.yaml"),
        *root.glob("deploy/charts/*/Chart.yaml"),
        *root.glob("deploy/charts/*/values.yaml"),
    ]
    return {str(path): hashlib.sha256(path.read_bytes()).hexdigest() for path in inputs}


def service(**changes: object) -> dict[str, Any]:
    """A service fit to download: a published image, nothing built, nothing exposed or mounted."""
    return {"image": f"{IMAGE}:{VERSION}", **changes}


def proxy(**changes: object) -> dict[str, Any]:
    return service(ports=[{"host_ip": "127.0.0.1", "published": "8080"}], **changes)


class Versions(unittest.TestCase):
    def test_an_alpha_version_is_accepted_as_written(self) -> None:
        self.assertEqual(package_alpha.parse_version(VERSION), VERSION)
        self.assertEqual(package_alpha.parse_version("2027.1.0-alpha.1"), "2027.1.0-alpha.1")

    def test_a_tag_a_release_a_candidate_and_padded_numbers_are_refused(self) -> None:
        for text in (
            f"v{VERSION}",
            "0.1.0-alpha.2",
            "026.12.0-alpha.1",
            "02026.12.0-alpha.1",
            "2026.0.0-alpha.1",
            "2026.01.0-alpha.1",
            "2026.13.0-alpha.1",
            "2026.12.00-alpha.1",
            "2026.12.0-alpha.01",
            "2026.12.0-alpha.0",
            "2026.12.0-rc.1",
            "2026.12.0",
            f"{VERSION}/extra",
            VERSION + "1" * 128,
        ):
            with self.subTest(text=text), self.assertRaises(PackagingError) as refused:
                package_alpha.parse_version(text)
            self.assertEqual(refused.exception.reason, Reason.NOT_AN_ALPHA_VERSION)

    def test_every_staged_image_carries_the_version(self) -> None:
        self.assertEqual(
            package_alpha.images(VERSION),
            {
                "PRINTER": f"{IMAGE}:{VERSION}",
                "FILAMENT": f"{IMAGE}-filament:{VERSION}",
                "PROJECTS": f"{IMAGE}-projects:{VERSION}",
                "USB": f"{IMAGE}-usb:{VERSION}",
            },
        )


class ComposeBundles(unittest.TestCase):
    def problems(
        self, services: dict[str, Any], files: tuple[str, ...] = ("compose.yaml", "Caddyfile")
    ) -> list[tuple[Problem, str]]:
        return package_alpha.compose_problems({"services": services}, BUNDLE, files)

    def test_a_bundle_of_published_images_behind_a_local_proxy_is_fit_to_download(self) -> None:
        mounted = proxy(volumes=[{"type": "bind", "source": "/bundle/Caddyfile"}, {"type": "volume", "source": "data"}])
        self.assertEqual(self.problems({"proxy": mounted, "prism3d": service()}), [])

    def test_a_service_that_builds_or_names_no_image_is_refused(self) -> None:
        found = self.problems({"proxy": proxy(), "prism3d": service(build={"context": "."}), "filament": {}})
        self.assertEqual(found, [(Problem.BUILDS_AN_IMAGE, "prism3d"), (Problem.HAS_NO_IMAGE, "filament")])

    def test_only_the_proxy_may_publish_a_port(self) -> None:
        exposed = service(ports=[{"host_ip": "127.0.0.1", "published": "5432"}])
        self.assertEqual(
            self.problems({"proxy": proxy(), "postgres": exposed}),
            [(Problem.PUBLISHES_FROM_THE_WRONG_SERVICE, "postgres")],
        )
        self.assertEqual(self.problems({"proxy": service()}), [(Problem.PUBLISHES_FROM_THE_WRONG_SERVICE, "proxy")])

    def test_with_tailscale_only_tailscale_may_publish_a_port(self) -> None:
        self.assertEqual(self.problems({"tailscale": proxy(), "proxy": service()}), [])
        self.assertEqual(
            self.problems({"tailscale": proxy(), "proxy": proxy()}),
            [(Problem.PUBLISHES_FROM_THE_WRONG_SERVICE, "proxy")],
        )

    def test_a_port_published_beyond_this_machine_is_refused(self) -> None:
        for host in ("0.0.0.0", "", None):
            open_proxy = service(ports=[{"host_ip": host, "published": "8080"}])
            with self.subTest(host=host):
                self.assertEqual(
                    self.problems({"proxy": open_proxy}), [(Problem.PUBLISHES_BEYOND_THIS_MACHINE, "proxy")]
                )

    def test_a_bind_mount_of_a_file_the_bundle_does_not_carry_is_refused(self) -> None:
        for source in ("/etc/passwd", "/bundle/compose.override.yaml", "/elsewhere/Caddyfile"):
            mounted = proxy(volumes=[{"type": "bind", "source": source}])
            with self.subTest(source=source):
                self.assertEqual(
                    self.problems({"proxy": mounted}), [(Problem.MOUNTS_A_FILE_OUTSIDE_THE_BUNDLE, "proxy")]
                )

    def test_every_other_compose_file_is_rendered_with_its_base(self) -> None:
        workshop, filament = BUNDLES
        self.assertEqual(
            package_alpha.overlays(workshop),
            [
                "deploy/compose/external-db.yaml",
                "deploy/compose/managed-clips.yaml",
                "deploy/compose/no-projects.yaml",
                "deploy/compose/no-searxng.yaml",
                "deploy/compose/no-workflow.yaml",
                "deploy/compose/postgres.yaml",
                "deploy/compose/project-s3.yaml",
                "deploy/compose/tailscale.yaml",
                "deploy/compose/telemetry.yaml",
                "deploy/compose/usb-camera.yaml",
            ],
        )
        self.assertEqual(
            package_alpha.overlays(filament),
            ["deploy/compose/filament.external-db.yaml", "deploy/compose/filament.postgres.yaml"],
        )


class Checksums(unittest.TestCase):
    def test_charts_are_listed_before_compose_downloads_each_by_name(self) -> None:
        with TemporaryDirectory() as temp:
            names = ["prism3d-compose-1.tar.gz", "prism3d-postgres-1.tgz", "filament-compose-1.tar.gz", "prism3d-1.tgz"]
            for name in names:
                (Path(temp) / name).write_bytes(name.encode())
            (Path(temp) / "SHA256SUMS").write_text("")
            lines = package_alpha.checksum_lines(list(Path(temp).iterdir()))
        ordered = ["prism3d-1.tgz", "prism3d-postgres-1.tgz", "filament-compose-1.tar.gz", "prism3d-compose-1.tar.gz"]
        # sha256sum --check reads this exact format.
        self.assertEqual(lines, "".join(f"{hashlib.sha256(name.encode()).hexdigest()}  {name}\n" for name in ordered))


class Refusals(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.tmp = Path(os.path.realpath(directory.name))
        self.out = self.tmp / "downloads"

    def refused(self, version: str, out: str, root: str, units: frozenset[str] = products.ALL) -> Reason:
        with self.assertRaises(PackagingError) as refused:
            package_alpha.package(version, out, root, units)
        return refused.exception.reason

    def test_an_empty_shared_only_or_unknown_selection_never_creates_an_output_directory(self) -> None:
        for units in (frozenset(), frozenset({"postgres"}), frozenset({"filament", "projects"})):
            with self.subTest(units=units):
                self.assertEqual(self.refused(VERSION, str(self.out), str(ROOT), units), Reason.INVALID_SELECTION)
                self.assertFalse(self.out.exists())

    def test_a_folder_that_is_not_a_checkout_is_refused(self) -> None:
        self.assertEqual(self.refused(VERSION, str(self.out), str(self.tmp)), Reason.MISSING_CHART)

    def test_an_output_directory_with_even_a_hidden_file_is_refused(self) -> None:
        self.out.mkdir()
        (self.out / ".hidden").touch()
        self.assertEqual(self.refused(VERSION, str(self.out), str(ROOT)), Reason.OUTPUT_NOT_EMPTY)
        self.assertEqual([path.name for path in self.out.iterdir()], [".hidden"])

    def test_an_output_directory_reached_through_a_symlink_is_refused(self) -> None:
        (self.tmp / "real").mkdir()
        self.out.symlink_to(self.tmp / "real")
        self.assertEqual(self.refused(VERSION, str(self.out), str(ROOT)), Reason.UNSAFE_OUTPUT)
        self.assertEqual(self.refused(VERSION, "", str(ROOT)), Reason.UNSAFE_OUTPUT)

    def test_a_symlinked_or_empty_input_is_not_staged(self) -> None:
        source = self.tmp / "source"
        source.mkdir()
        (source / "real").write_text("content")
        (source / "link").symlink_to(source / "real")
        (source / "empty").touch()
        for name in ("link", "empty", "absent"):
            with self.subTest(name=name), self.assertRaises(PackagingError) as refused:
                package_alpha.stage_files(source, self.tmp / "staged", [name])
            self.assertEqual(refused.exception.reason, Reason.UNSAFE_INPUT)
        self.assertFalse((self.tmp / "staged").exists())

    def test_the_command_reports_a_refusal_as_a_failed_exit(self) -> None:
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(package_alpha.main([VERSION]), 1)
            self.assertEqual(package_alpha.main(["1.2.3", str(self.out), str(ROOT)]), 1)
        self.assertFalse(self.out.exists())

    def stage_bundle(self) -> tuple[Path, Path]:
        stage = self.tmp / "staged"
        stage.mkdir()
        (stage / "compose.yaml").write_bytes(b"original")
        return stage, self.tmp / "compose.tar.gz"

    def test_an_archive_with_different_bytes_is_refused(self) -> None:
        stage, archive = self.stage_bundle()
        package_alpha.archive_bundle(stage, ("compose.yaml",), archive)
        (stage / "compose.yaml").write_bytes(b"modified")
        with self.assertRaises(PackagingError) as refused:
            package_alpha.verify_bundle_archive(stage, ("compose.yaml",), archive)
        self.assertEqual(refused.exception.reason, Reason.INVALID_ARCHIVE)
        self.assertEqual(refused.exception.subject, "compose.yaml")

    def test_an_archive_with_an_extra_file_is_refused(self) -> None:
        stage, archive = self.stage_bundle()
        (stage / "extra.yaml").write_bytes(b"extra")
        package_alpha.archive_bundle(stage, ("compose.yaml", "extra.yaml"), archive)
        with self.assertRaises(PackagingError) as refused:
            package_alpha.verify_bundle_archive(stage, ("compose.yaml",), archive)
        self.assertEqual(refused.exception.reason, Reason.INVALID_ARCHIVE)

    def test_the_expected_file_must_be_a_regular_member(self) -> None:
        stage, archive = self.stage_bundle()
        with tarfile.open(archive, "w:gz") as tar:
            link = tarfile.TarInfo("compose.yaml")
            link.type = tarfile.SYMTYPE
            link.linkname = "fixture.yaml"
            tar.addfile(link)
        with self.assertRaises(PackagingError) as refused:
            package_alpha.verify_bundle_archive(stage, ("compose.yaml",), archive)
        self.assertEqual(refused.exception.reason, Reason.INVALID_ARCHIVE)
        self.assertEqual(refused.exception.subject, "compose.yaml")

    def test_an_unreadable_archive_is_a_packaging_refusal(self) -> None:
        stage, archive = self.stage_bundle()
        archive.write_bytes(b"not an archive")
        with self.assertRaises(PackagingError) as refused:
            package_alpha.verify_bundle_archive(stage, ("compose.yaml",), archive)
        self.assertEqual(refused.exception.reason, Reason.INVALID_ARCHIVE)


class SelectiveDownloads(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.tmp = Path(directory.name).resolve()
        self.out = self.tmp / "downloads"

    def check_downloads(self, expected: list[str]) -> None:
        self.assertCountEqual([path.name for path in self.out.iterdir()], [*expected, "SHA256SUMS"])
        checksums = "".join(
            f"{hashlib.sha256((self.out / name).read_bytes()).hexdigest()}  {name}\n" for name in expected
        )
        self.assertEqual((self.out / "SHA256SUMS").read_text(), checksums)
        for name in expected:
            with tarfile.open(self.out / name) as archive:
                archive.extractall(self.tmp, filter="data")

    def test_standalone_filament_without_workshop_or_postgres_sources(self) -> None:
        source = self.tmp / "source"
        package_alpha.stage_files(ROOT, source, BUNDLES[1].files)
        chart = Path("deploy/charts/filament")
        package_alpha.stage_files(
            ROOT / chart, source / chart, ("Chart.yaml", "values.yaml", *package_alpha.CHARTS[1].files)
        )
        package_alpha.package(VERSION, str(self.out), str(source), frozenset({"filament"}))
        self.check_downloads([f"filament-{VERSION}.tgz", f"filament-compose-{VERSION}.tar.gz"])
        self.assertEqual(yaml(self.tmp / "filament/values.yaml")["image"], f"{IMAGE}-filament:{VERSION}")
        services = yaml(self.tmp / "compose.filament.yaml")["services"]
        self.assertEqual(services["filament"]["image"], f"{IMAGE}-filament:{VERSION}")

    def test_workshop_with_the_shared_chart_keeps_the_backing_service_and_usb_variant_together(self) -> None:
        package_alpha.package(VERSION, str(self.out), str(ROOT), frozenset({"workshop", "postgres"}))
        self.check_downloads(
            [f"prism3d-{VERSION}.tgz", f"prism3d-postgres-{VERSION}.tgz", f"prism3d-compose-{VERSION}.tar.gz"]
        )
        values = yaml(self.tmp / "prism3d/values.yaml")
        self.assertEqual(values["image"], f"{IMAGE}:{VERSION}")
        self.assertEqual(values["projects"]["image"], f"{IMAGE}-projects:{VERSION}")
        services = yaml(self.tmp / "compose.yaml")["services"]
        self.assertEqual(services["projects"]["image"], f"{IMAGE}-projects:{VERSION}")
        usb = yaml(self.tmp / "deploy/compose/usb-camera.yaml")["services"]
        self.assertEqual(usb["prism3d"]["image"], f"{IMAGE}-usb:{VERSION}")


class Downloads(unittest.TestCase):
    """Package this checkout once with the real helm, yq and Compose, then inspect what a person would download."""

    out: ClassVar[Path]
    tmp: ClassVar[Path]
    before: ClassVar[dict[str, str]]
    after: ClassVar[dict[str, str]]

    @classmethod
    def setUpClass(cls) -> None:
        directory = TemporaryDirectory()
        cls.addClassCleanup(directory.cleanup)
        cls.tmp = Path(os.path.realpath(directory.name))
        cls.out = cls.tmp / "downloads"
        cls.before = digests(ROOT)
        # A value from the packager's shell must not reach a download.
        with (
            patch.dict(os.environ, {"PRISM3D_PUBLIC_URL": "https://ambient.invalid"}),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            package_alpha.package(VERSION, str(cls.out), str(ROOT))
        cls.after = digests(ROOT)
        for archive in cls.out.glob("*.t*gz"):
            with tarfile.open(archive) as tar:
                tar.extractall(cls.tmp, filter="data")

    def members(self, name: str) -> list[str]:
        with tarfile.open(self.out / name) as tar:
            return sorted(tar.getnames())

    def test_packaging_leaves_the_checkout_as_it_was(self) -> None:
        self.assertEqual(self.after, self.before)

    def test_the_output_holds_only_the_five_downloads_and_their_checksums(self) -> None:
        charts = [f"{name}-{VERSION}.tgz" for name in ("filament", "prism3d", "prism3d-postgres")]
        bundles = [f"{name}-compose-{VERSION}.tar.gz" for name in ("filament", "prism3d")]
        self.assertEqual(sorted(path.name for path in self.out.iterdir()), sorted([*charts, *bundles, "SHA256SUMS"]))
        expected = "".join(
            f"{hashlib.sha256((self.out / name).read_bytes()).hexdigest()}  {name}\n" for name in [*charts, *bundles]
        )
        self.assertEqual((self.out / "SHA256SUMS").read_text(), expected)

    def test_the_output_is_private_to_the_packager(self) -> None:
        self.assertEqual(self.out.stat().st_mode & 0o777, 0o700)

    def test_each_chart_carries_only_its_own_files(self) -> None:
        templates = ["_health.tpl", "_helpers.tpl", "clip-storage.yaml", "proxy.yaml", "workshop.yaml"]
        self.assertEqual(
            self.members(f"prism3d-{VERSION}.tgz"),
            sorted(
                [
                    f"prism3d/{name}"
                    for name in ("Chart.yaml", "values.yaml", "values.schema.json", "Caddyfile", "health.yaml")
                ]
                + [f"prism3d/templates/{name}" for name in templates]
            ),
        )
        self.assertEqual(
            self.members(f"filament-{VERSION}.tgz"),
            sorted(
                [f"filament/{name}" for name in ("Chart.yaml", "values.yaml", "values.schema.json", "Caddyfile")]
                + ["filament/templates/deployment.yaml", "filament/templates/proxy.yaml"]
            ),
        )
        self.assertEqual(
            self.members(f"prism3d-postgres-{VERSION}.tgz"),
            ["prism3d-postgres/Chart.yaml", "prism3d-postgres/templates/database.yaml", "prism3d-postgres/values.yaml"],
        )

    def test_workshop_chart_creates_the_retained_claim_it_mounts_for_managed_clips(self) -> None:
        values = (
            f"{package_alpha.SITE},settingsKeySecret=settings,"
            "projects.enabled=false,workflow=false,managedClips.enabled=true"
        )
        chart = self.out / f"prism3d-{VERSION}.tgz"
        rendered = helm_template("check", chart, values, kube_version=package_alpha.KUBERNETES)
        volumes = index(at(by_kind(rendered), "StatefulSet", "spec", "template", "spec", "volumes"))
        claim = at(volumes, "clip-storage", "persistentVolumeClaim", "claimName")
        self.assertEqual(claim, "prism3d-check-clips")
        claims = [
            obj
            for obj in rendered
            if at(obj, "kind") == "PersistentVolumeClaim" and at(obj, "metadata", "name") == claim
        ]
        self.assertEqual(len(claims), 1)
        self.assertEqual(at(claims[0], "metadata", "annotations", "helm.sh/resource-policy"), "keep")

    def test_workshop_compose_mounts_managed_clips_without_projects(self) -> None:
        files = ["compose.yaml", "deploy/compose/no-projects.yaml", "deploy/compose/managed-clips.yaml"]
        services = package_alpha.render_compose(self.tmp, files)["services"]
        self.assertNotIn("projects", services)
        workshop = services["prism3d"]
        directory = "/var/lib/prism3d/storage"
        self.assertEqual(workshop["environment"]["PRISM3D_CLIP_STORAGE_DIR"], directory)
        mounts = index(workshop["volumes"], "target")
        self.assertEqual(at(mounts, directory, "source"), "clip_storage")

    def test_each_chart_is_named_versioned_and_traced_to_this_repository(self) -> None:
        for name in ("prism3d", "filament", "prism3d-postgres"):
            chart = yaml(self.tmp / name / "Chart.yaml")
            with self.subTest(chart=name):
                self.assertEqual(chart["name"], name)
                self.assertEqual(chart["version"], VERSION)
                self.assertEqual(chart["appVersion"], VERSION)
                self.assertEqual(
                    chart["annotations"]["org.opencontainers.image.source"], "https://github.com/prism3d-app/prism3d"
                )

    def test_each_compose_download_carries_only_its_own_files_owned_by_nobody(self) -> None:
        for bundle in BUNDLES:
            with (
                self.subTest(product=bundle.product),
                tarfile.open(self.out / f"{bundle.product}-compose-{VERSION}.tar.gz") as tar,
            ):
                self.assertEqual(sorted(tar.getnames()), sorted(bundle.files))
                self.assertEqual(
                    {(member.uid, member.gid, member.uname, member.gname) for member in tar}, {(0, 0, "", "")}
                )

    def test_the_proxy_policy_is_shipped_byte_for_byte(self) -> None:
        for product in ("prism3d", "filament"):
            policy = (ROOT / "deploy" / "charts" / product / "Caddyfile").read_bytes()
            with self.subTest(product=product):
                self.assertEqual((self.tmp / product / "Caddyfile").read_bytes(), policy)
                self.assertEqual((self.tmp / "deploy" / "charts" / product / "Caddyfile").read_bytes(), policy)

    def test_compose_files_change_only_by_naming_published_images_instead_of_builds(self) -> None:
        edited = {name for bundle in BUNDLES for name in bundle.edits}
        for name in [name for bundle in BUNDLES for name in (bundle.base, *package_alpha.overlays(bundle))]:
            with self.subTest(file=name):
                if name not in edited:
                    self.assertEqual((self.tmp / name).read_bytes(), (ROOT / name).read_bytes())
                    continue
                expected, actual = yaml(ROOT / name), yaml(self.tmp / name)
                for each in expected["services"].values():
                    each.pop("build", None)
                for each in ("prism3d", "filament", "projects", "workshop-schema"):
                    actual["services"].get(each, {}).pop("image", None)
                self.assertEqual(actual, expected)

    def test_charts_and_compose_files_name_the_published_images_for_this_version(self) -> None:
        values = yaml(self.tmp / "prism3d" / "values.yaml")
        self.assertEqual(values["image"], f"{IMAGE}:{VERSION}")
        self.assertNotIn("filamentImage", values)
        self.assertEqual(values["projects"]["image"], f"{IMAGE}-projects:{VERSION}")
        self.assertEqual(yaml(self.tmp / "filament" / "values.yaml")["image"], f"{IMAGE}-filament:{VERSION}")
        workshop = yaml(self.tmp / "compose.yaml")["services"]
        self.assertEqual(workshop["prism3d"]["image"], f"{IMAGE}:{VERSION}")
        self.assertEqual(workshop["workshop-schema"]["image"], f"{IMAGE}:{VERSION}")
        self.assertEqual(workshop["projects"]["image"], f"{IMAGE}-projects:{VERSION}")
        self.assertNotIn("filament", workshop)
        standalone = yaml(self.tmp / "compose.filament.yaml")["services"]
        self.assertEqual(standalone["filament"]["image"], f"{IMAGE}-filament:{VERSION}")
        usb = yaml(self.tmp / "deploy/compose/usb-camera.yaml")["services"]
        self.assertEqual(usb["prism3d"]["image"], f"{IMAGE}-usb:{VERSION}")


if __name__ == "__main__":
    unittest.main()
