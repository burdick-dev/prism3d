import unittest
from tempfile import TemporaryDirectory

from tools.process import ROOT, run


class Checkout(unittest.TestCase):
    def test_cloud_setup_succeeds_without_a_toolchain(self) -> None:
        with TemporaryDirectory() as empty:
            run([ROOT / ".agents/setup"], cwd=ROOT, env={"HOME": empty, "PATH": empty}, capture=True)
