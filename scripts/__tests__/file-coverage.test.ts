import { expect, test } from "bun:test";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { changedSources, fileCoverage, needsBaseline, prSources, reportFileCoverage } from "../file-coverage";

const { flags, ignore } = Bun.YAML.parse(readFileSync(resolve(import.meta.dir, "../../codecov.yml"), "utf8"));
const path = "crates/prism3d/src/pages.rs";
const web = "web/src/new screen.tsx";
const added = { path };
const modified = { path, previous: path };
const file = (hits: number, lines = 100, name = path) => ({ name, totals: { hits, lines } });

test("new files cannot borrow coverage from another file or an unrelated base path", () => {
  const files = [file(94), file(100, 100, web)];
  const result = fileCoverage([added, { path: web }], files, [file(90)]);
  expect(result).toHaveLength(1);
  expect(result[0]).toContain(path);
  expect(result[0]).toContain("95%");
  expect(fileCoverage([added], [file(95)], [])).toEqual([]);
});

test.each([
  [50, 89, false],
  [50, 90, true],
  [90, 90, true],
  [93, 92, false],
  [93, 93, true],
  [93, 94, true],
  [95, 94, false],
  [99, 95, true],
])("modified file from %i to %i", (before, after, passes) => {
  expect(fileCoverage([modified], [file(after)], [file(before)])).toHaveLength(passes ? 0 : 1);
});

test("compare exact ratios, even when the displayed percentages match", () => {
  expect(fileCoverage([modified], [file(92999, 100000)], [file(93)])).toHaveLength(1);
  expect(fileCoverage([modified], [file(23, 25)], [file(92)])).toEqual([]);
  expect(fileCoverage([added], [file(94999, 100000)], [])).toHaveLength(1);
});

test("missing head evidence fails, missing historical file requires 95%, untouched debt is not gated", () => {
  expect(fileCoverage([added, { path: web }], [], [])).toHaveLength(2);
  expect(fileCoverage([modified], [file(94)], [])).toHaveLength(1);
  expect(fileCoverage([modified], [file(95), file(1, 100, web)], [])).toEqual([]);
  expect(() => fileCoverage([added], [file(0, 0)], [])).toThrow();
  expect(() => fileCoverage([modified], [file(91)], [file(120)])).toThrow();
});

test("only a modified file below 95% needs the base report", () => {
  expect(needsBaseline([added], [file(94)])).toBe(false);
  expect(needsBaseline([modified], [file(95), file(60, 100, web)])).toBe(false);
  expect(needsBaseline([modified], [file(94)])).toBe(true);
});

test("list all failures in the job summary before failing the gate", () => {
  const dir = mkdtempSync(join(tmpdir(), "file-summary-"));
  try {
    const summary = join(dir, "summary");
    const failures = fileCoverage([modified, { path: web }], [file(91)], [file(93)]);
    expect(() => reportFileCoverage(failures, 2, summary)).toThrow("2 of 2");
    const text = readFileSync(summary, "utf8");
    expect(text).toContain(`${path}: 91% (91/100), requires 93%`);
    expect(text).toContain(`${web}: missing`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("use the old path for a rename, but not for a move from outside production code", () => {
  const old = "web/src/old screen.tsx";
  const host = "host/service/src/pages.rs";
  const changes = changedSources(`R085\0${old}\0${web}\0R069\0${path}\0${host}\0R100\0scripts/foo.rs\0${path}\0`, ignore);
  expect(changes).toEqual([{ path: web, previous: old }, { path: host, previous: path }, added]);
  const failures = fileCoverage(
    changes,
    [file(94, 100, web), file(94, 100, host), file(100)],
    [file(93, 100, old), file(93)],
  );
  expect(failures).toEqual([]);
});

test("new-layout app, host and shared sources qualify for whole-file coverage", () => {
  const paths = ["apps/sample/web/src/elements/record/record.ts", "host/web/src/session.ts", "shared/web/src/config.ts"];
  expect(changedSources(paths.map((name) => `A\0${name}\0`).join(""), ignore)).toEqual(paths.map((path) => ({ path })));
});

test("the Codecov web flag retains nested app sources but not app service sources", () => {
  const patterns = flags.web.paths.map((path: string) => new Bun.Glob(path.includes("*") ? path : `${path}**`));
  const accepts = (path: string) => patterns.some((pattern: Bun.Glob) => pattern.match(path));
  expect(accepts("apps/sample/web/src/elements/record/record.ts")).toBe(true);
  expect(accepts("apps/filament/service/src/lib.rs")).toBe(false);
});

test("exclude test sources, declarations, entry points, non-source and Codecov ignores", () => {
  const skipped = [
    "crates/filament/tests/inventory.rs",
    "crates/prism3d/src/feature/tests.rs",
    "crates/prism3d/src/feature_tests.rs",
    "crates/prism3d/src/feature/tests/fixtures.rs",
    "host/service/tests/pages.rs",
    "host/service/src/pages/tests.rs",
    "web/src/__tests__/helpers.ts",
    "web/src/feature.test.ts",
    "web/src/test/fixtures.tsx",
    "web/src/workshop/fixtures.ts",
    "web/src/filament/main.tsx",
    "web/src/vite-env.d.ts",
    "web/src/layout.css",
    "apps/sample/web/src/elements/record/__tests__/record.test.ts",
    "apps/sample/web/vite.config.ts",
    "host/web/src/main.ts",
    "shared/web/src/sample-api.d.ts",
    "e2e/workshop.spec.ts",
    "scripts/codecov.ts",
  ];
  expect(changedSources(skipped.map((name) => `M\0${name}\0`).join(""), ignore)).toEqual([]);
  expect(changedSources(`M\0${path}\0`, [...ignore, "crates/prism3d/src/**"])).toEqual([]);
});

test("read real Git rename records and exclude deletions", () => {
  const dir = mkdtempSync(join(tmpdir(), "file-coverage-"));
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir, encoding: "utf8" });
  try {
    git("init", "-q");
    git("config", "user.name", "Test");
    git("config", "user.email", "test@example.com");
    const old = "web/src/old.tsx";
    mkdirSync(join(dir, "web/src"), { recursive: true });
    writeFileSync(join(dir, old), "export const example = 42;");
    writeFileSync(join(dir, "web/src/deleted.ts"), "discard");
    git("add", ".");
    git("commit", "--no-gpg-sign", "-qm", "base");
    renameSync(join(dir, old), join(dir, web));
    git("rm", "-q", "web/src/deleted.ts");
    git("add", ".");
    git("commit", "--no-gpg-sign", "-qm", "move");
    expect(prSources("HEAD^", ignore, dir)).toEqual([{ path: web, previous: old }]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
