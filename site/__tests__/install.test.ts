import { expect, test } from "bun:test";
import { readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { repository } from "../../shared/web/__tests__/help/fixtures.ts";
import "../../shared/web/__tests__/setup.ts";
import { copyCode } from "../src/copy.ts";

function build(root: string) {
  return Bun.spawnSync(["node", "node_modules/astro/bin/astro.mjs", "build"], {
    cwd: root,
    env: { ...process.env, ASTRO_TELEMETRY_DISABLED: "1" },
  });
}

test("a missing release include fails Astro; both restored files appear as literal, copyable text", () => {
  const compose = 'name: "fixture & <example>"\n';
  const commands = "printf '%s' '<fixture>'\n";
  const site = join(import.meta.dirname, "..");
  const root = repository({
    "src/components/ReleaseCode.astro": readFileSync(join(site, "src/components/ReleaseCode.astro")),
    "src/copy.ts": readFileSync(join(site, "src/copy.ts")),
    "src/pages/index.astro": `---
import ReleaseCode from "../components/ReleaseCode.astro";
import compose from "../../compose.yaml?raw";
import commands from "../../start.txt?raw";
---
<ReleaseCode title="compose.yaml" content={compose} />
<ReleaseCode title="Terminal" content={commands} />`,
    "compose.yaml": compose,
  });
  symlinkSync(join(site, "node_modules"), join(root, "node_modules"));
  expect(build(root).exitCode).toBe(1);
  writeFileSync(join(root, "start.txt"), commands);
  const result = build(root);
  expect(result.exitCode, result.stderr.toString()).toBe(0);
  const template = document.createElement("template");
  template.innerHTML = readFileSync(join(root, "dist/index.html"), "utf8");
  const blocks = template.content.querySelectorAll("figure");
  expect(Array.from(blocks, (block) => block.querySelector("code")?.textContent)).toEqual([compose, commands]);
  expect(template.content.querySelectorAll("figcaption button").length).toBe(2);
});

test("Copy distinguishes unavailable, refused and successful clipboard writes and permits retry", async () => {
  const button = document.createElement("button");
  const content = "example:\n  value: '<fixture>'\n";
  await copyCode(button, content, undefined);
  expect(button.dataset["copy"]).toBe("unavailable");
  await copyCode(button, content, { writeText: () => Promise.reject(new Error("denied")) });
  expect(button.dataset["copy"]).toBe("failed");
  expect(button.disabled).toBe(false);
  let copied = "";
  await copyCode(button, content, {
    async writeText(value) {
      copied = value;
    },
  });
  expect(button.dataset["copy"]).toBe("copied");
  expect(copied).toBe(content);
});
