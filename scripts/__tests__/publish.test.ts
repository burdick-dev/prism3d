import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const path = resolve(import.meta.dir, "../../.github/workflows/publish.yml");
const workflow = Bun.YAML.parse(readFileSync(path, "utf8"));

test("only an alpha tag push can start publication, never a merge or CI completion", () => {
  expect(workflow.on).toEqual({ push: { tags: ["v*.*.*-alpha.*"] } });
  expect(workflow.jobs.plan.if).toContain("vars.GHCR_PUBLISH == 'true'");
  expect(workflow.jobs.plan.if).toContain("github.ref_type == 'tag'");
  expect(workflow.jobs.plan.if).toContain("github.ref_protected");
  expect(workflow.jobs.plan.if).toContain("github.event.created");
  expect(workflow.jobs.plan.if).toContain("!github.event.deleted");
});

test("each publishing job requires its predecessor to succeed, including anonymous verification", () => {
  const chain = ["plan", "build", "publish", "public", "promote", "prerelease"];
  for (const [index, name] of chain.entries()) {
    if (index === 0) continue;
    expect(workflow.jobs[name].needs).toBe(chain[index - 1]);
    expect(workflow.jobs[name].if).toBeUndefined();
  }
});
