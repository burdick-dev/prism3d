import { afterEach, beforeEach, expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const repo = resolve(import.meta.dir, "../..");
const workflow = readFileSync(join(repo, ".github/workflows/repowise-evidence.yml"), "utf8");
const { jobs } = Bun.YAML.parse(workflow) as { jobs: { evidence: { steps: { id?: string; run?: string }[] } } };
const profileStep = jobs.evidence.steps.find((step) => step.id === "profile")?.run;
if (!profileStep) throw new Error("Missing Repowise profile step");

const mockPerf = `
sudo() {
  case "$2" in
    record) return 0 ;;
    script)
      printf 'filament-servic 123\\n\\t100 filament::catalog::open\\n'
      if [ "$WITH_SOURCE" = yes ]; then printf '  /repo/crates/filament/src/catalog.rs:30\\n'; fi
      printf '\\n'
      printf '%s\\n' \\
        'addr2line /root/.debug/.build-id/aa/elf: could not read first record' \\
        'perf: another diagnostic' \\
        'addr2line /root/.debug/.build-id/bb/elf: could not read first record' \\
        'addr2line /root/.debug/.build-id/aa/elf: could not read first record' \\
        'addr2line /root/.debug/.build-id/aa/elf: could not read first record' \\
        'addr2line /root/.debug/.build-id/aa/elf: could not read delimiter record' >&2
      return "$PERF_EXIT"
      ;;
  esac
  return 1
}
c++filt() { cat; }
`;

let root: string;
beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "perf-diagnostics-"));
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

function profile({ perfExit = 0, withSource = true } = {}) {
  return Bun.spawnSync(["bash", "-e", "-o", "pipefail", "-c", `${mockPerf}\n${profileStep}`], {
    cwd: repo,
    env: {
      PATH: process.env.PATH,
      RUNNER_TEMP: root,
      GITHUB_OUTPUT: join(root, "output"),
      PROFILE_FORMAT: "collapsed",
      PERF_EXIT: String(perfExit),
      WITH_SOURCE: withSource ? "yes" : "no",
    },
  });
}

test("profiling groups only repeated first-record warnings for the same ELF", () => {
  const result = profile();
  expect(result.exitCode).toBe(0);
  expect(result.stderr.toString().trim().split("\n")).toEqual([
    "perf: another diagnostic",
    "addr2line /root/.debug/.build-id/aa/elf: could not read delimiter record",
    "addr2line /root/.debug/.build-id/aa/elf: could not read first record (3 occurrences)",
    "addr2line /root/.debug/.build-id/bb/elf: could not read first record",
  ]);
  expect(readFileSync(join(root, "filament-catalog.collapsed"), "utf8")).toBe(
    "filament::catalog::open (/repo/crates/filament/src/catalog.rs:30) 1\n",
  );
});

test("summarizing warnings does not turn perf failure into success", () => {
  const result = profile({ perfExit: 7 });
  expect(result.exitCode).toBe(7);
  expect(result.stderr.toString()).toContain("3 occurrences");
  expect(existsSync(join(root, "output"))).toBe(false);
});

test("profiling still fails when no filament source locations resolved", () => {
  const result = profile({ withSource: false });
  expect(result.exitCode).toBe(1);
  expect(result.stdout.toString()).toContain("perf did not resolve any filament catalog source locations");
});
