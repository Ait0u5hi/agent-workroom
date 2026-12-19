"""Every link to this repository names its home, BitmancyLabs/agent-workroom.

The repository moved from a personal account to the BitmancyLabs organisation. GitHub redirects the old address
for now, but the redirect ends if a repository with the old name appears there again, and an install command or a
`gh attestation verify --repo` that names the old owner would then fetch from, or trust, the wrong place.
"""

import pathlib
import re
import subprocess
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
HOME = "BitmancyLabs/agent-workroom"
# owner/agent-workroom as it appears in a URL, a `--repo` argument or a raw file address.
ADDRESS = re.compile(r"(?<![\w.-])([\w.-]+)/agent-workroom(?![\w.-])")


def tracked_files():
    out = subprocess.run(
        ["git", "ls-files", "-z"], cwd=ROOT, check=True, capture_output=True
    ).stdout
    return [ROOT / p for p in out.decode().split("\0") if p]


def wrong_addresses(text):
    """Return each owner/agent-workroom in text whose owner is not BitmancyLabs."""
    found = []
    for m in ADDRESS.finditer(text):
        owner = m.group(1)
        # Only GitHub addresses count; a folder named agent-workroom is not one.
        before = text[max(0, m.start() - 40) : m.start()]
        if not re.search(r"(github\.com/|githubusercontent\.com/|--repo\s+|repos/)$", before):
            continue
        if f"{owner}/agent-workroom" != HOME:
            found.append(m.group(0))
    return found


class RepoAddressTest(unittest.TestCase):
    def test_finds_an_old_owner(self):
        self.assertEqual(
            wrong_addresses("git clone https://github.com/someone/agent-workroom"),
            ["someone/agent-workroom"],
        )
        self.assertEqual(wrong_addresses("gh attestation verify x --repo someone/agent-workroom"), ["someone/agent-workroom"])
        self.assertEqual(wrong_addresses("https://github.com/BitmancyLabs/agent-workroom/releases"), [])
        self.assertEqual(wrong_addresses("cd ~/projects/agent-workroom"), [])

    def test_tracked_files_link_to_the_org_repository(self):
        problems = []
        for path in tracked_files():
            # This file holds wrong addresses on purpose, as examples for the test above.
            if path == pathlib.Path(__file__).resolve():
                continue
            if not path.is_file() or path.suffix in {".png", ".jpg", ".woff2", ".ico"}:
                continue
            try:
                text = path.read_text(encoding="utf-8")
            except (UnicodeDecodeError, OSError):
                continue
            for hit in wrong_addresses(text):
                problems.append(f"{path.relative_to(ROOT)}: {hit}")
        self.assertEqual(problems, [], f"links that do not name {HOME}")


if __name__ == "__main__":
    unittest.main()
