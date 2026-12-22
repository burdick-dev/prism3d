import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";

export type Change = { path: string; previous?: string };
export type Totals = { hits: number; lines: number };
export type FileReport = { name: string; totals: Totals };

export const webSourceRoots = ["web/src", "apps/*/web/src", "host/web/src", "shared/web/src"];
const webSources = webSourceRoots.map((root) => new Bun.Glob(`${root}/**/*.{ts,tsx}`));

export function webSource(path: string) {
  return (
    webSources.some((pattern) => pattern.match(path)) &&
    !path.includes("/__tests__/") &&
    !/\.test\.tsx?$/.test(path) &&
    !path.endsWith(".d.ts") &&
    !path.endsWith("/main.tsx") &&
    path !== "host/web/src/main.ts"
  );
}

// Match the production sources instrumented by cargo-llvm-cov and web-coverage.ts.
function production(path: string, ignored: Bun.Glob[]) {
  if (ignored.some((pattern) => pattern.match(path))) return false;
  if (/^(?:crates\/[^/]+|host\/service)\/src\/.*\.rs$/s.test(path)) {
    return !/[/_]tests(?:\.rs$|\/)/.test(path);
  }
  return webSource(path);
}

export function changedSources(diff: string, ignore: string[]): Change[] {
  const ignored = ignore.map((pattern) => new Bun.Glob(pattern));
  const fields = diff.split("\0");
  const changes: Change[] = [];
  for (let i = 0; i < fields.length - 1; ) {
    const status = fields[i++];
    const old = fields[i++];
    const path = status.startsWith("R") ? fields[i++] : old;
    if (!production(path, ignored)) continue;
    const existing = status !== "A" && production(old, ignored);
    changes.push(existing ? { path, previous: old } : { path });
  }
  return changes;
}

export function prSources(base: string, ignore: string[], cwd = process.cwd()) {
  // HEAD is the tested merge tree. Compare it to its base parent, not the previous PR push.
  const args = ["diff", "--name-status", "-z", "--find-renames", "--diff-filter=AMRT", base, "HEAD", "--"];
  const diff = execFileSync("git", args, { cwd, encoding: "utf8" });
  return changedSources(diff, ignore);
}

export function checkedTotals(totals: Totals | null, label: string) {
  if (!totals || !Number.isSafeInteger(totals.lines) || !Number.isSafeInteger(totals.hits)) {
    throw new Error(`Missing Codecov totals for ${label}`);
  }
  if (totals.lines <= 0 || totals.hits < 0 || totals.hits > totals.lines) {
    throw new Error(`Invalid Codecov totals for ${label}`);
  }
  return totals;
}

const floor = { hits: 90, lines: 100 };
const target = { hits: 95, lines: 100 };

function below(actual: Totals, required: Totals) {
  return actual.hits * required.lines < required.hits * actual.lines;
}

function minimum(previous: string | undefined, baseline: Map<string, Totals>) {
  if (!previous || !baseline.has(previous)) return target;
  const prior = checkedTotals(baseline.get(previous) ?? null, previous);
  if (!below(prior, target)) return target;
  return below(prior, floor) ? floor : prior;
}

function display({ hits, lines }: Totals) {
  return `${Number(((100 * hits) / lines).toFixed(2))}% (${hits}/${lines})`;
}

// No historical score can raise the requirement above 95%.
export function needsBaseline(changes: Change[], head: FileReport[]) {
  const existing = new Set(changes.filter((file) => file.previous).map((file) => file.path));
  return head.some(({ name, totals }) => existing.has(name) && below(checkedTotals(totals, name), target));
}

export function fileCoverage(changes: Change[], head: FileReport[], base: FileReport[]) {
  const current = new Map(head.map((file) => [file.name, file.totals]));
  const baseline = new Map(base.map((file) => [file.name, file.totals]));
  const failures: string[] = [];
  for (const { path, previous } of changes) {
    const totals = current.get(path);
    if (!totals) {
      failures.push(`${path}: missing Codecov file coverage`);
      continue;
    }
    const actual = checkedTotals(totals, path);
    const required = minimum(previous, baseline);
    if (below(actual, required)) failures.push(`${path}: ${display(actual)}, requires ${display(required)}`);
  }
  return failures;
}

export function reportFileCoverage(failures: string[], count: number, summary = process.env.GITHUB_STEP_SUMMARY) {
  const title = `Whole-file coverage: ${failures.length} of ${count} changed source files failed`;
  const details = failures.map((failure) => `    ${failure.replace(/[\r\n]/g, " ")}`);
  if (summary) {
    appendFileSync(summary, `### ${title}\n\n${details.join("\n")}\n`);
  }
  if (failures.length) throw new Error([title, ...details].join("\n"));
  console.log(title);
}
