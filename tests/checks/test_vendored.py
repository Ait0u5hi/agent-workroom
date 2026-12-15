"""Every file listed in scripts/vendored.sha256 is a byte-for-byte copy of its source."""
import hashlib
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
LIST = ROOT / "scripts" / "vendored.sha256"


def entries():
    for line in LIST.read_text(encoding="utf-8").splitlines():
        if line.strip() and not line.startswith("#"):
            digest, rel = line.split(None, 1)
            yield digest, rel.lstrip("*")


class TestVendored(unittest.TestCase):
    def test_list_is_not_empty(self):
        self.assertTrue(list(entries()))

    def test_each_copy_matches_its_hash(self):
        for digest, rel in entries():
            with self.subTest(rel):
                got = hashlib.sha256((ROOT / rel).read_bytes()).hexdigest()
                self.assertEqual(got, digest, f"{rel} differs from the copy recorded in {LIST.name}; "
                                 "change it in its source repository and copy it again")


if __name__ == "__main__":
    unittest.main()
