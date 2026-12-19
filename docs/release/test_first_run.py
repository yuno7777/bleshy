"""Regression checks for the Windows package verifier."""

import os
import struct
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from first_run import check_glb, clean_env


class FirstRunTests(unittest.TestCase):
    def test_environment_does_not_forward_user_configuration(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp) / "New user"
            windows = Path(tmp) / "Windows"
            with patch.dict(
                os.environ,
                {
                    "SystemRoot": str(windows),
                    "PATH": "tools",
                    "BLESHY_EMPTY": "1",
                    "USERPROFILE": "old",
                    "API_KEY": "sentinel",
                },
                clear=True,
            ):
                env = clean_env(home)
            self.assertNotIn("BLESHY_EMPTY", env)
            self.assertNotIn("API_KEY", env)
            self.assertEqual(
                env["PATH"].split(os.pathsep), [str(windows / "System32"), str(windows)]
            )
            self.assertEqual(Path(env["USERPROFILE"]), home)
            for key in ("TEMP", "TMP", "APPDATA", "LOCALAPPDATA"):
                self.assertIn(home, Path(env[key]).parents)
                self.assertTrue(Path(env[key]).is_dir())

    def test_rejects_empty_wrong_version_and_truncated_exports(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "radio.glb"
            for data in (
                b"",
                struct.pack("<4sII", b"glTF", 2, 12),
                struct.pack("<4sII", b"glTF", 1, 16) + b"test",
                struct.pack("<4sII", b"glTF", 2, 32) + b"test",
            ):
                with self.subTest(data=data):
                    path.write_bytes(data)
                    with self.assertRaises(ValueError):
                        check_glb(path)


if __name__ == "__main__":
    unittest.main()
