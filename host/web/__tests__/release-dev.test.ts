import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { Window } from "happy-dom";
import { createServer } from "vite";
import { readAppBuild } from "../app-build.ts";

for (const [mode, mount, owner, assets] of [
  ["workshop", "/", "printers", "/assets/"],
  ["filament", "/filament/", "filament", "/filament/assets/"],
  ["projects", "/", "projects", "/projects/assets/"],
] as const) {
  test(`${mode} dev serves its entry at ${mount} and serves the owning publication unchanged`, async () => {
    const server = await createServer({
      configFile: resolve(import.meta.dirname, "../release.config.ts"),
      mode,
      server: { host: "127.0.0.1", port: 0, watch: null, ws: false },
    });
    const window = new Window({ settings: { disableJavaScriptEvaluation: true } });
    try {
      await server.listen();
      const address = server.httpServer?.address();
      if (!address || typeof address === "string") throw new Error("Vite did not bind a TCP port");
      const origin = `http://127.0.0.1:${address.port}`;
      const response = await fetch(`${origin}${mount}`, { redirect: "manual" });
      expect(response.status).toBe(200);
      const document = new window.DOMParser().parseFromString(await response.text(), "text/html");
      const imports: { imports: Record<string, string> } = JSON.parse(
        document.querySelector('script[type="importmap"]')?.textContent ?? "",
      );
      const { artifacts, manifest } = readAppBuild(owner);
      const element = manifest.elements[0];
      if (!element) throw new Error(`Expected a built publication for ${owner}`);
      const path = `${assets}apps/${owner}/${element.script}`;
      expect(imports.imports[element.module]).toBe(path);
      const publication = await fetch(`${origin}${path}`);
      expect(publication.status).toBe(200);
      expect(publication.headers.get("content-type")).toBe("text/javascript");
      expect(Buffer.from(await publication.arrayBuffer())).toEqual(readFileSync(resolve(artifacts, element.script)));
      const help = await fetch(`${origin}${assets}apps/${owner}/help/index.json`);
      expect(help.headers.get("content-type")).toBe("application/json");
      const actual: unknown = await help.json();
      const expected: unknown = JSON.parse(readFileSync(resolve(artifacts, "help/index.json"), "utf8"));
      expect(actual).toEqual(expected);
    } finally {
      await server.close();
      await window.close();
    }
  });
}
