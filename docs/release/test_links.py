"""Run the release link checker against a small, tracked documentation tree."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

CHECKER = Path(__file__).with_name("links.py").resolve()
PICTURE = """
<picture>
  <source media="(prefers-color-scheme: dark)"
          srcset="//example.org/logo.svg 1x, images/dark.svg 2x">
  <img src="images/light.svg" alt="Logo">
</picture>
"""


class PictureLinks(unittest.TestCase):
    def check_links(self, text, *images):
        with tempfile.TemporaryDirectory() as directory:
            docs = Path(directory) / "docs"
            (docs / "images").mkdir(parents=True)
            (docs / "guide.md").write_text(text, encoding="utf-8")
            for image in images:
                (docs / "images" / image).touch()
            subprocess.run(["git", "init", "-q"], cwd=directory, check=True)
            subprocess.run(["git", "add", "docs"], cwd=directory, check=True)
            return subprocess.run(
                [sys.executable, CHECKER], cwd=directory, text=True, capture_output=True
            )

    def test_missing_dark_variant(self):
        result = self.check_links(PICTURE, "light.svg")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stderr.strip(), "docs/guide.md -> images/dark.svg")

    def test_missing_fallback(self):
        result = self.check_links(PICTURE, "dark.svg")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stderr.strip(), "docs/guide.md -> images/light.svg")

    def test_img_srcset_after_data_url(self):
        result = self.check_links(
            '<img srcset="data:image/gif;base64,R0lGODlh, images/large.svg 2x">'
        )
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stderr.strip(), "docs/guide.md -> images/large.svg")

    def test_valid_pair_with_remote_and_fenced_examples(self):
        examples = """
<img src="https://example.org/remote.svg">
```html
<img src="example.svg">
```
~~~html
<source srcset="example.svg">
~~~
"""
        result = self.check_links(PICTURE + examples, "dark.svg", "light.svg")
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
