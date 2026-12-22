import os
import subprocess
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.process import ROOT
from tools.workflows import load, step

# Stand in for perf and the demangler only. The step's own shell and the real Python tools run.
STAND_INS = r"""
sudo() {
  case "$2" in
    record) return 0 ;;
    script)
      printf 'filament-servic 123\n\t100 filament::catalog::open\n'
      if [ "$WITH_SOURCE" = yes ]; then printf '  /repo/crates/filament/src/catalog.rs:30\n'; fi
      printf '\n'
      printf '%s\n' \
        'addr2line /root/.debug/.build-id/aa/elf: could not read first record' \
        'addr2line /root/.debug/.build-id/aa/elf: could not read first record' >&2
      return "$PERF_EXIT"
      ;;
  esac
  return 1
}
c++filt() { cat; }
"""


class ProfileStep(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.temp = Path(directory.name)
        workflow = load(".github/workflows/repowise-evidence.yml")
        self.script = step(workflow["jobs"]["evidence"], step_id="profile")["run"]

    def profile(self, perf_exit: int = 0, with_source: bool = True, profile_format: str = "collapsed") -> int:
        env = {
            "PATH": os.environ["PATH"],
            "RUNNER_TEMP": str(self.temp),
            "GITHUB_OUTPUT": str(self.temp / "output"),
            "PROFILE_FORMAT": profile_format,
            "PERF_EXIT": str(perf_exit),
            "WITH_SOURCE": "yes" if with_source else "no",
        }
        command = ["bash", "-e", "-o", "pipefail", "-c", f"{STAND_INS}\n{self.script}"]
        return subprocess.run(command, cwd=ROOT, env=env, capture_output=True, check=False).returncode

    def outputs(self) -> dict[str, str]:
        lines = (self.temp / "output").read_text().splitlines()
        return dict(line.split("=", 1) for line in lines)

    def test_a_resolved_profile_is_published_and_named_for_the_upload_step(self) -> None:
        self.assertEqual(self.profile(), 0)
        collapsed = self.temp / "filament-catalog.collapsed"
        self.assertEqual(self.outputs(), {"path": str(collapsed), "format": "collapsed"})
        # The folded line is the format Repowise reads: one stack, then its sample count.
        self.assertEqual(collapsed.read_text(), "filament::catalog::open (/repo/crates/filament/src/catalog.rs:30) 1\n")

    def test_speedscope_is_published_when_that_format_is_asked_for(self) -> None:
        self.assertEqual(self.profile(profile_format="speedscope"), 0)
        encoded = self.temp / "filament-catalog.speedscope.json"
        self.assertEqual(self.outputs(), {"path": str(encoded), "format": "speedscope"})

    def test_a_perf_failure_fails_the_step_with_its_status_and_publishes_nothing(self) -> None:
        self.assertEqual(self.profile(perf_exit=7), 7)
        self.assertFalse((self.temp / "output").exists())

    def test_a_profile_with_no_filament_source_fails_the_step_and_publishes_nothing(self) -> None:
        self.assertEqual(self.profile(with_source=False), 1)
        self.assertFalse((self.temp / "output").exists())
        self.assertFalse((self.temp / "filament-catalog.collapsed").exists())
