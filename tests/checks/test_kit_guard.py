"""Tests for the kit's guard (web-app/src/components/workbench/kit-guard.mjs, run by `make design`): the page's own source
passes; a copy of the page that calls crypto.randomUUID or navigator.clipboard bare, or starts React with no
ErrorBoundary, is refused with each lesson's name, and so is an edited kit file. Needs Node.js; without it the tests
say so and are skipped, but not in CI."""
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
WEB = ROOT / "crates" / "workroom" / "web-app"
KIT = WEB / "src" / "components" / "workbench"
NODE = shutil.which("node")


def guard(app):
    r = subprocess.run([NODE, str(app / "src" / "components" / "workbench" / "kit-guard.mjs"), str(app)], capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


@unittest.skipUnless(NODE or os.environ.get("CI"), "no Node.js on this machine")
class TestKitGuard(unittest.TestCase):
    def test_the_page_passes(self):
        code, out = guard(WEB)
        self.assertEqual(code, 0, out)
        self.assertIn("1 root(s) behind an ErrorBoundary", out)

    def test_each_lesson_and_an_edited_kit_file_are_refused(self):
        with tempfile.TemporaryDirectory() as d:
            app = pathlib.Path(d)
            (app / "package.json").write_text('{"name": "planted"}\n')
            shutil.copytree(KIT, app / "src" / "components" / "workbench")
            (app / "src" / "main.tsx").write_text('import { createRoot } from "react-dom/client";\n'
                                                  'createRoot(document.getElementById("app")!).render(<p />);\n')
            (app / "src" / "attach.ts").write_text("export const key = () => crypto.randomUUID();\n")
            (app / "src" / "copy.ts").write_text("export const copy = (t: string) => navigator.clipboard.writeText(t);\n")
            code, out = guard(app)
            self.assertEqual(code, 1, out)
            for lesson in ("bare-random-uuid  src/attach.ts:1", "bare-clipboard  src/copy.ts:1", "no-error-boundary  src/main.tsx"):
                self.assertIn(lesson, out)
            # Fixed as the kit says, the same app passes.
            (app / "src" / "main.tsx").write_text('import { createRoot } from "react-dom/client";\n'
                                                  'import { ErrorBoundary } from "@/components/workbench/error-boundary";\n'
                                                  'createRoot(document.getElementById("app")!).render(<ErrorBoundary><p /></ErrorBoundary>);\n')
            (app / "src" / "attach.ts").write_text('import { newId } from "@/components/workbench/id";\nexport const key = () => newId();\n')
            (app / "src" / "copy.ts").write_text('import { copyText } from "@/components/workbench/copy";\nexport const copy = (t: string) => copyText(t);\n')
            code, out = guard(app)
            self.assertEqual(code, 0, out)
            # A kit file changed in the app is refused: the copy is read-only, the change goes to the design source.
            idf = app / "src" / "components" / "workbench" / "id.ts"
            idf.write_text(idf.read_text() + "// changed here\n")
            code, out = guard(app)
            self.assertEqual(code, 1, out)
            self.assertIn("kit  edited: id.ts", out)


if __name__ == "__main__":
    unittest.main()
