"""Contracts for scanning committed blobs without following symlinks."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


CHECKER = Path(__file__).parents[1] / "check-tracked-api-keys.py"
FAKE_COMPTE_KEY = "FAKE-COMPTE-KEY-DO-NOT-USE-00000000000000000000"


class TrackedApiKeyContractTests(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.TemporaryDirectory()
        self.repo = Path(self.temp_dir.name)
        subprocess.run(["git", "init", "--quiet"], cwd=self.repo, check=True)

    def tearDown(self):
        self.temp_dir.cleanup()

    def run_checker(self):
        return subprocess.run(
            [sys.executable, str(CHECKER)],
            cwd=self.repo,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_rejects_unprefixed_rgaa_compte_api_key(self):
        path = self.repo / "tracked.env.example"
        path.write_text(f"RGAA_COMPTE_API_KEY={FAKE_COMPTE_KEY}\n", encoding="utf-8")
        subprocess.run(["git", "add", str(path)], cwd=self.repo, check=True)

        self.assertNotEqual(self.run_checker().returncode, 0)

    def test_scans_the_blob_of_a_dangling_tracked_symlink(self):
        link = self.repo / "settings-link"
        link.symlink_to(f"RGAA_COMPTE_API_KEY={FAKE_COMPTE_KEY}")
        subprocess.run(["git", "add", str(link)], cwd=self.repo, check=True)

        self.assertNotEqual(self.run_checker().returncode, 0)

    def test_fails_closed_on_a_blob_above_the_scan_limit(self):
        path = self.repo / "large.bin"
        path.write_bytes(b"0" * (16 * 1024 * 1024 + 1))
        subprocess.run(["git", "add", str(path)], cwd=self.repo, check=True)

        result = self.run_checker()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("too large to scan safely", result.stderr)


if __name__ == "__main__":
    unittest.main()
