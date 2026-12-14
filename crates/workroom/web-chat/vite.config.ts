// Builds the task's reply box into ../web/chat.js, one file the Rust program embeds, so building Workroom needs no
// Node. `make chat` runs this; CI builds it again and fails when the committed file differs from what this source makes.
import fs from "node:fs";
import path from "node:path";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

// The licence of every package whose code is in chat.js, written beside it as chat-licences.txt and served with it.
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
      this.emitFile({ type: "asset", fileName: "chat-licences.txt",
        source: `chat.js holds code from these packages, each under the licence that follows its name.\n\n${parts.join("\n" + "-".repeat(72) + "\n\n")}` });
    },
  };
}

export default defineConfig({
  plugins: [react(), licences()],
  build: { outDir: "../web", emptyOutDir: false, chunkSizeWarningLimit: 1200, sourcemap: false, modulePreload: false,
    rolldownOptions: { input: "src/main.tsx", output: { format: "es", entryFileNames: "chat.js", codeSplitting: false } } },
});
