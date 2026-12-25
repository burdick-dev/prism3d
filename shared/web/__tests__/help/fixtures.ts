import { onTestFinished } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { AppManifest } from "../../src/manifest.ts";

export function repository(files: Readonly<Record<string, string | Uint8Array>>) {
  const root = mkdtempSync(join(tmpdir(), "help-check-"));
  onTestFinished(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "apps"));
  for (const [name, content] of Object.entries(files)) {
    mkdirSync(dirname(join(root, name)), { recursive: true });
    writeFileSync(join(root, name), content);
  }
  return root;
}

export const page = (id: string, body = "Body.\n", title = "A page") => `---\nid: ${id}\ntitle: ${title}\n---\n${body}`;

export function appManifest(id: string): AppManifest {
  return {
    id,
    routes: [{ path: `/${id}`, element: `${id}-page` }],
    sidebar: [],
    settingsSections: [],
    elements: [{ tag: `${id}-page` }],
    uses: [],
  };
}
