import { expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const workflow = Bun.YAML.parse(readFileSync(resolve(import.meta.dir, "../../.github/workflows/repo.yml"), "utf8"));
const gate = workflow.jobs.repository;

test.each([
  ["apps/sample/web/src/record.ts", false, true],
  ["host/web/src/main.ts", false, true],
  ["shared/web/src/config.ts", false, true],
  ["shared/contracts/src/lib.rs", true, false],
  ["docs/development/ci.md", false, false],
  ["bun.lock", false, true],
  ["e2e/bare-host.browser.ts", false, true],
  ["scripts/web-coverage.ts", false, true],
  ["scripts/__tests__/lit-build.sh", false, true],
  ["scripts/__tests__/web-coverage.sh", false, true],
  [".github/workflows/main-coverage.yml", true, true],
])("select the existing CI suites for %s", (path, rust, web) => {
  const dir = mkdtempSync(join(tmpdir(), "ci-filter-"));
  try {
    writeFileSync(
      join(dir, "git"),
      '#!/bin/sh\n[ "$*" = "diff --no-renames --name-only base HEAD" ] || exit 2\nprintf "%s\\n" "$CHANGED"\n',
      { mode: 0o700 },
    );
    const output = join(dir, "outputs");
    const filter = workflow.jobs.changes.steps.find((step: { id?: string }) => step.id === "filter");
    const result = Bun.spawnSync(["bash", "-c", filter.run], {
      env: { PATH: `${dir}:${process.env.PATH}`, BASE: "base", RUNNER_TEMP: dir, GITHUB_OUTPUT: output, CHANGED: path },
    });
    expect(result.exitCode).toBe(0);
    expect(Object.fromEntries(readFileSync(output, "utf8").trim().split("\n").map((line) => line.split("=")))).toEqual({
      rust: String(rust),
      web: String(web),
    });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

function results(rust: boolean, web: boolean) {
  const selected = (needed: boolean) => ({ result: needed ? "success" : "skipped" });
  return {
    changes: { result: "success", outputs: { rust: String(rust), web: String(web) } },
    scripts: selected(true),
    lint: selected(true),
    "rust-lint": selected(rust),
    "rust-shard": selected(rust),
    "rust-build": selected(rust),
    rust: selected(true),
    "web-build": selected(web),
    web: selected(true),
    e2e: selected(rust || web),
    coverage: selected(rust || web),
  };
}

function evaluate(jobs: ReturnType<typeof results>) {
  const result = Bun.spawnSync(["python3", "-c", gate.steps[0].run], {
    env: { PATH: process.env.PATH, JOBS: JSON.stringify(jobs) },
  });
  return { code: result.exitCode, error: result.stderr.toString() };
}

test("Repository always evaluates all other jobs, including new ones", () => {
  expect(gate.name).toBe("Repository");
  expect(gate.if).toBe("always()");
  expect(gate.needs.toSorted()).toEqual(Object.keys(workflow.jobs).filter((name) => name !== "repository").sort());
});

test("coverage can start before E2E finishes, but Repository still requires both", () => {
  const jobs = results(true, true);
  const needs = workflow.jobs.coverage.needs;
  expect(needs.toSorted()).toEqual(["changes", "lint", "rust", "scripts", "web"]);
  jobs.e2e.result = "failure";
  expect(evaluate(jobs).error).toContain("e2e");
});

test.each([
  [true, true],
  [true, false],
  [false, true],
  [false, false],
])("accepts only the intended skips for rust=%s web=%s", (rust, web) => {
  expect(evaluate(results(rust, web)).code).toBe(0);
});

test.each(["failure", "cancelled", "skipped"])("rejects any required job reporting %s", (state) => {
  const jobs = results(true, true);
  for (const name of Object.keys(jobs) as (keyof typeof jobs)[]) {
    jobs[name].result = state;
    const result = evaluate(jobs);
    expect(result.code).not.toBe(0);
    expect(result.error).toContain(name);
    jobs[name].result = "success";
  }
});

test("missing change-filter output is not a documentation-only change", () => {
  const jobs = results(false, false);
  jobs.changes.outputs.rust = "";
  expect(evaluate(jobs).code).not.toBe(0);
});

test("rejects a missing or empty second report before the first upload", () => {
  const action = resolve(import.meta.dir, "../../.github/actions/publish-coverage/action.yml");
  const { steps } = Bun.YAML.parse(readFileSync(action, "utf8")).runs;
  const dir = mkdtempSync(join(tmpdir(), "lcov-"));
  try {
    const rust = join(dir, "rust.info");
    const web = join(dir, "web.info");
    const validate = (rustPath: string, webPath: string) =>
      Bun.spawnSync(["bash", "-e", "-c", steps[0].run], {
        env: { PATH: process.env.PATH, RUST_REPORT: rustPath, WEB_REPORT: webPath },
      }).exitCode;
    const report = "SF:source\nDA:1,1\nend_of_record\n";
    writeFileSync(rust, report);
    expect(validate("", "")).not.toBe(0);
    expect(validate(rust, "")).toBe(0);
    expect(validate(rust, web)).not.toBe(0);
    writeFileSync(web, "");
    expect(validate(rust, web)).not.toBe(0);
    writeFileSync(web, report);
    expect(validate("", web)).toBe(0);
    expect(validate(rust, web)).toBe(0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
