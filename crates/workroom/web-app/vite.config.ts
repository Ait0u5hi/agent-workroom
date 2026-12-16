// Builds the page's React program into ../web/ui.js and ../web/ui.css, fixed names the Rust program embeds, so building
// Workroom needs no Node. `make web` runs this; CI builds it again and fails when the committed files differ from what
// this source makes.
import fs from "node:fs";
import path from "node:path";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// The licence of every package whose code is in ui.js or ui.css, written beside them as ui-licences.txt and served too.
function licences(): Plugin {
  return {
    name: "workroom-licences",
    generateBundle(_, bundle) {
      const dirs = new Set<string>();
      for (const out of Object.values(bundle)) {
        if (out.type !== "chunk") continue;
        for (const id of Object.keys(out.modules)) {
          const at = id.lastIndexOf("/node_modules/");
          if (at < 0) continue;
          const rest = id.slice(at + "/node_modules/".length).split("/");
          dirs.add(id.slice(0, at) + "/node_modules/" + rest.slice(0, rest[0].startsWith("@") ? 2 : 1).join("/"));
        }
      }
      const name = (dir: string) => dir.slice(dir.lastIndexOf("/node_modules/") + "/node_modules/".length);
      const parts = [...dirs].sort((a, b) => name(a).localeCompare(name(b), "en") || a.localeCompare(b, "en")).map((dir) => {
        const pkg = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
        const file = fs.readdirSync(dir).find((f) => /^(licen[cs]e|copying)(\.(md|txt))?$/i.test(f));
        const text = file ? fs.readFileSync(path.join(dir, file), "utf8").trim() : `${pkg.license} (the package carries no licence file)`;
        return `${pkg.name} ${pkg.version} (${pkg.license})\n\n${text}\n`;
      });
      this.emitFile({ type: "asset", fileName: "ui-licences.txt",
        source: `ui.js and ui.css hold code from these packages, each under the licence that follows its name.\n\n${parts.join("\n" + "-".repeat(72) + "\n\n")}` });
    },
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), licences()],
  // `@/` is the app's src, as shadcn/ui and the design kit write their imports. "sonner" is Workroom's own toast strip
  // (src/lib/sonner-shim.ts), so the kit's toasts and the page's are one.
  resolve: { alias: { "@": path.resolve(import.meta.dirname, "src"), sonner: path.resolve(import.meta.dirname, "src/lib/sonner-shim.ts") } },
  build: { outDir: "../web", emptyOutDir: false, cssCodeSplit: false, chunkSizeWarningLimit: 1200, sourcemap: false, modulePreload: false,
    rolldownOptions: { input: "src/main.tsx", output: { format: "es", entryFileNames: "ui.js", assetFileNames: (a) => (a.names?.[0]?.endsWith(".css") ? "ui.css" : "[name][extname]"), codeSplitting: false } } },
});
