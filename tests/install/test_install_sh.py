"""Tests for scripts/install.sh, run with stand-ins for the two programs: no network, no Rust, no root.

Each test runs the script as a person would, in a home folder of its own, and judges what it left behind."""
import hashlib
import os
import pathlib
import shutil
import subprocess
import tarfile
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "install.sh"


def stand_in(path, version):
    """A program that answers --version, and writes every other call's words to a file beside it."""
    path.write_text(
        "#!/bin/sh\n"
        f'if [ "$1" = --version ]; then echo "workroom {version}"; exit 0; fi\n'
        'echo "$@" >> "$(dirname "$0")/calls.txt"\n'
    )
    path.chmod(0o755)


class InstallScript(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp())
        self.home = self.tmp / "home"
        self.home.mkdir()
        self.bin = self.home / ".local" / "bin"
        self.fakes = self.tmp / "fakes"
        self.fakes.mkdir()

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def archive(self, version="0.1.0", arch="x86_64"):
        """An archive laid out as `make dist` lays it out, and a SHA256SUMS file for it."""
        name = f"workroom-{version}-{arch}-linux"
        folder = self.tmp / "build" / name
        folder.mkdir(parents=True)
        stand_in(folder / "workroom", version)
        stand_in(folder / "workroom-fence", version)
        (folder / "LICENSE").write_text("Apache-2.0\n")
        path = self.tmp / f"{name}.tar.gz"
        with tarfile.open(path, "w:gz") as t:
            t.add(folder, arcname=name)
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        sums = self.tmp / "SHA256SUMS"
        sums.write_text(f"{digest}  {path.name}\n")
        return path, sums

    def run_script(self, *words, path_has_bin=False, script=SCRIPT):
        env = {
            "HOME": str(self.home),
            "PATH": os.pathsep.join(
                ([str(self.bin)] if path_has_bin else []) + [str(self.fakes), "/usr/bin", "/bin"]
            ),
        }
        return subprocess.run(["sh", str(script), *words], env=env, capture_output=True, text=True, timeout=120)

    def test_an_archive_that_matches_its_sums_is_installed_side_by_side(self):
        archive, sums = self.archive()
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("matches SHA256SUMS", r.stdout)
        for p in ("workroom", "workroom-fence"):
            self.assertTrue(os.access(self.bin / p, os.X_OK), p)
        self.assertIn("Installed: workroom 0.1.0", r.stdout)
        # Not on PATH: the line to add is printed, and the next steps name the program by its path.
        self.assertIn(f'export PATH="{self.bin}:$PATH"', r.stdout)
        self.assertIn(f"{self.bin}/workroom setup", r.stdout)
        self.assertEqual(list(self.bin.glob(".*.new")), [], "no half-written copy is left")

    def test_an_archive_that_does_not_match_is_refused_and_nothing_is_installed(self):
        archive, sums = self.archive()
        sums.write_text(f"{'0' * 64}  {archive.name}\n")
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("does not match its SHA256SUMS line", r.stderr)
        self.assertFalse((self.bin / "workroom").exists())

    def test_sums_without_a_line_for_the_archive_are_refused(self):
        archive, sums = self.archive()
        sums.write_text(f"{'0' * 64}  workroom-9.9.9-x86_64-linux.tar.gz\n")
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("has no line for", r.stderr)
        self.assertFalse((self.bin / "workroom").exists())

    def test_running_it_again_replaces_the_programs_with_the_new_ones(self):
        old, sums = self.archive("0.1.0")
        self.assertEqual(self.run_script("--archive", str(old), "--sha256sums", str(sums)).returncode, 0)
        new, sums = self.archive("0.2.0")
        r = self.run_script("--archive", str(new), "--sha256sums", str(sums), path_has_bin=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("Installed: workroom 0.2.0", r.stdout)
        # On PATH now: no PATH line, and the next steps say plain `workroom`.
        self.assertNotIn("export PATH", r.stdout)
        self.assertIn("  workroom setup", r.stdout)

    def test_a_dry_run_changes_nothing(self):
        archive, sums = self.archive()
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums), "--dry-run")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("then mv -f it to", r.stdout)
        self.assertIn("Nothing was changed", r.stdout)
        self.assertFalse(self.bin.exists())

    def test_uninstall_takes_the_programs_out_and_keeps_the_data(self):
        archive, sums = self.archive()
        self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        data = self.home / ".local" / "share" / "workroom"
        data.mkdir(parents=True)
        (data / "workroom.db").write_text("kept")
        r = self.run_script("--uninstall")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertFalse((self.bin / "workroom").exists())
        self.assertFalse((self.bin / "workroom-fence").exists())
        self.assertEqual((data / "workroom.db").read_text(), "kept")
        self.assertIn("Your data and settings are kept", r.stdout)

    def test_uninstall_takes_the_service_out_first(self):
        archive, sums = self.archive()
        self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        unit = self.home / ".config" / "systemd" / "user" / "workroom.service"
        unit.parent.mkdir(parents=True)
        unit.write_text("[Service]\n")
        calls = self.bin / "calls.txt"
        self.run_script("--uninstall")
        # The stand-in wrote its words before it was removed with the folder's programs.
        self.assertEqual(calls.read_text().split("\n")[0], "service uninstall")

    def test_service_asks_the_installed_program_to_install_the_service(self):
        archive, sums = self.archive()
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums), "--service")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual((self.bin / "calls.txt").read_text(), "service install\n")

    def test_a_machine_it_is_not_built_for_is_refused(self):
        (self.fakes / "uname").write_text('#!/bin/sh\ncase $1 in -s) echo Linux ;; -m) echo riscv64 ;; esac\n')
        (self.fakes / "uname").chmod(0o755)
        archive, sums = self.archive()
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("no build for riscv64", r.stderr)
        self.assertFalse((self.bin / "workroom").exists())

    def test_from_a_clone_it_builds_that_clone_with_cargo(self):
        for tool in ("cargo", "cc"):
            (self.fakes / tool).write_text("#!/bin/sh\nexit 0\n")
            (self.fakes / tool).chmod(0o755)
        r = self.run_script("--from-source", "--dry-run")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn(f"Building Workroom from this clone: {ROOT}", r.stdout)
        self.assertIn(f"would run: cd {ROOT} && cargo build --locked --release --workspace", r.stdout)

    def test_without_rust_or_a_compiler_it_says_what_to_install(self):
        # A PATH with no cargo and no cc: the script must name both, and stop before building.
        bare = self.tmp / "bare"
        bare.mkdir()
        for tool in ("sh", "uname", "dirname", "cat", "mkdir", "rm", "mktemp", "basename"):
            found = shutil.which(tool)
            if found:
                (bare / tool).symlink_to(found)
        env = {"HOME": str(self.home), "PATH": str(bare)}
        r = subprocess.run(["sh", str(SCRIPT), "--from-source"], env=env, capture_output=True, text=True, timeout=60)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("rustup", r.stderr)
        self.assertIn("a C compiler", r.stderr)
        self.assertFalse((self.bin / "workroom").exists())
        # Said before anything is fetched: nothing was cloned for a build that could not run.
        self.assertFalse((self.home / ".cache" / "workroom").exists())

    def fake_curl(self, answer):
        """A curl that says /releases/latest leads to ANSWER, and fails for anything else."""
        (self.fakes / "curl").write_text(
            "#!/bin/sh\n"
            'for a in "$@"; do case $a in */releases/latest) printf %s "' + answer + '"; exit 0 ;; esac; done\n'
            "exit 22\n"
        )
        (self.fakes / "curl").chmod(0o755)
        for tool in ("cargo", "cc"):
            (self.fakes / tool).write_text("#!/bin/sh\nexit 0\n")
            (self.fakes / tool).chmod(0o755)

    def run_piped(self, *words):
        """The script as `curl ... | sh` runs it: from its text, with no file name to find a clone by."""
        env = {"HOME": str(self.home), "PATH": os.pathsep.join([str(self.fakes), "/usr/bin", "/bin"]),
               "WORKROOM_RELEASES_URL": "https://example.invalid/releases"}
        return subprocess.run(["sh", "-s", "--", *words], input=SCRIPT.read_text(), env=env, capture_output=True,
                              text=True, timeout=60)

    def test_with_a_release_it_downloads_that_release(self):
        self.fake_curl("https://example.invalid/releases/tag/v1.2.3")
        r = self.run_piped("--dry-run")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("would download https://example.invalid/releases/download/v1.2.3/workroom-1.2.3-", r.stdout)

    def test_only_a_page_that_says_there_is_no_release_leads_to_a_build(self):
        self.fake_curl("https://example.invalid/releases")
        r = self.run_piped("--dry-run")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("There is no release of Workroom yet", r.stdout)
        self.assertIn("cargo build --locked --release --workspace", r.stdout)

    def test_a_lookup_that_fails_stops_and_builds_nothing(self):
        for answer in ("", "https://example.invalid/login?return_to=releases", "https://example.invalid/releases/tag/x"):
            self.fake_curl(answer)
            r = self.run_piped("--dry-run")
            self.assertNotEqual(r.returncode, 0, answer)
            self.assertIn("could not find out whether there is a release", r.stderr)
            self.assertNotIn("cargo build", r.stdout)

    def test_a_folder_others_can_write_in_is_refused(self):
        archive, sums = self.archive()
        self.bin.mkdir(parents=True)
        self.bin.chmod(0o777)
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("others can write in", r.stderr)
        self.assertFalse((self.bin / "workroom").exists())
        # Sticky, as /tmp is, only whoever owns a file may replace it.
        self.bin.chmod(0o1777)
        self.assertEqual(self.run_script("--archive", str(archive), "--sha256sums", str(sums)).returncode, 0)

    def test_a_file_planted_where_a_copy_is_made_is_not_written_through(self):
        archive, sums = self.archive()
        self.bin.mkdir(parents=True)
        target = self.tmp / "target.txt"
        target.write_text("untouched")
        target.chmod(0o600)
        (self.bin / ".workroom.new").symlink_to(target)
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(target.read_text(), "untouched")
        self.assertEqual(target.stat().st_mode & 0o777, 0o600)

    def test_an_archive_whose_program_is_a_link_is_refused(self):
        archive, sums = self.archive()
        folder = self.tmp / "build" / "workroom-0.1.0-x86_64-linux"
        (folder / "workroom-fence").unlink()
        (folder / "workroom-fence").symlink_to("/bin/sh")
        linked = self.tmp / "linked.tar.gz"
        with tarfile.open(linked, "w:gz") as t:
            t.add(folder, arcname=folder.name)
        r = self.run_script("--archive", str(linked))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("or it is a link", r.stderr)
        self.assertFalse((self.bin / "workroom").exists())

    def test_a_ref_is_never_read_as_an_option(self):
        r = self.run_script("--from-source", "--ref", "--upload-pack=touch")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("--ref takes a branch or tag name", r.stderr)

    def test_help_names_every_option(self):
        r = self.run_script("--help")
        self.assertEqual(r.returncode, 0)
        for option in ("--dir", "--version", "--from-source", "--archive", "--sha256sums", "--service", "--dry-run", "--uninstall"):
            self.assertIn(option, r.stdout)


if __name__ == "__main__":
    unittest.main()
