// An accepted upload is only queued. Wait for this attempt's reports before asking
// Codecov to evaluate them, and for its verdict before allowing the PR to merge.
import { readFileSync } from "node:fs";
import {
  type Change,
  checkedTotals,
  type FileReport,
  fileCoverage,
  needsBaseline,
  prSources,
  reportFileCoverage,
  type Totals,
} from "./file-coverage";

type Upload = { upload_type: string; state: string; flags: string[]; name: string };
type Report = { commitid: string; state: string; totals: Totals | null; report?: { files: FileReport[] } };
type Check = {
  name: string;
  app: { id: number } | null;
  status: string;
  conclusion: string | null;
  completed_at: string | null;
};
type Status = { context: string; creator: { id: number } | null; state: string; updated_at: string };

export function uploadsReady(uploads: Upload[], flags: string[], attempt: string) {
  const merged = uploads.filter((upload) => upload.upload_type === "uploaded" && upload.state === "merged");
  return (
    flags.length > 0 &&
    flags.every((flag) => merged.some((upload) => upload.name === `${attempt}-${flag}` && upload.flags.includes(flag)))
  );
}

// Codecov posts patch results as either a check run or a commit status. Only
// accept the Codecov GitHub App (254) and codecov[bot] (22429695), not a namesake.
function checkResult(name: string, checks: Check[], since: string) {
  const check = checks.find((item) => item.name === name && item.app?.id === 254);
  if (!check) return;
  if (check.status !== "completed") return "pending";
  if (check.completed_at && check.completed_at > since) return check.conclusion ?? "error";
}

function commitStatus(name: string, statuses: Status[], since: string) {
  const status = statuses.find((item) => item.context === name && item.creator?.id === 22429695);
  if (status && status.updated_at > since) return status.state;
}

function resultFor(name: string, checks: Check[], statuses: Status[], since: string) {
  const results = [checkResult(name, checks, since), commitStatus(name, statuses, since)];
  for (const result of results) {
    if (result && result !== "success" && result !== "pending") throw new Error(`${name}: ${result}`);
  }
  return results.includes("pending") ? "pending" : results.find(Boolean);
}

export function verdict(checks: Check[], statuses: Status[], since: string) {
  const patch = resultFor("codecov/patch", checks, statuses, since);
  const project = resultFor("codecov/project", checks, statuses, since);
  return patch === "success" && project !== "pending";
}

// Codecov doesn't always publish a project status. Its commit report includes
// the combined coverage, including the carried-forward flag on a one-suite PR.
export function projectPassed(report: Report, sha: string, target: string) {
  if (report.commitid !== sha || report.state !== "complete") return false;
  const totals = checkedTotals(report.totals, "project");
  if (!/^\d+(\.\d+)?%$/.test(target)) throw new Error(`Invalid project target: ${target}`);
  if (totals.hits * 100 < totals.lines * Number.parseFloat(target)) {
    throw new Error(`Codecov project: ${totals.hits}/${totals.lines} lines covered, below ${target}`);
  }
  return true;
}

export async function waitFor(label: string, ready: () => Promise<boolean>, timeout = 180_000) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    if (await ready()) {
      console.log(`Verified ${label}`);
      return;
    }
    await Bun.sleep(10_000);
  }
  throw new Error(`Timed out waiting for ${label}`);
}

async function get<T>(url: string, token?: string): Promise<T | null> {
  const response = await fetch(url, {
    headers: token ? { Authorization: `Bearer ${token}` } : {},
    signal: AbortSignal.timeout(10_000),
  });
  if (response.status === 404 || response.status === 429 || response.status >= 500) return null;
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  return response.json();
}

function waitForUploads(commit: string) {
  const { GITHUB_RUN_ID, GITHUB_RUN_ATTEMPT, RUST_REPORT, WEB_REPORT } = process.env;
  const flags = [RUST_REPORT ? "rust" : "", WEB_REPORT ? "web" : ""].filter(Boolean);
  const attempt = `${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}`;
  return waitFor(`Codecov uploads ${flags.join(", ")} (${attempt})`, async () => {
    const data = await get<{ results: Upload[] }>(`${commit}uploads/?page_size=100`);
    return !!data && uploadsReady(data.results, flags, attempt);
  });
}

export function reportFiles(report: Report, sha: string) {
  if (report.commitid !== sha || report.state !== "complete") return null;
  if (!Array.isArray(report.report?.files) || !report.report.files.length) {
    throw new Error(`Missing Codecov file report for ${sha}`);
  }
  return report.report.files;
}

async function checkFiles(changes: Change[], head: FileReport[], commits: string, baseSha: string) {
  let base: FileReport[] = [];
  if (needsBaseline(changes, head)) {
    const baseline = await get<Report>(`${commits}/${baseSha}/`);
    const files = baseline && reportFiles(baseline, baseSha);
    if (!files) return false;
    base = files;
  }
  reportFileCoverage(fileCoverage(changes, head, base), changes.length);
  return true;
}

async function githubVerdict(github: string, token: string, since: string) {
  const [checks, statuses] = await Promise.all([
    get<{ check_runs: Check[] }>(`${github}/check-runs?app_id=254&per_page=100`, token),
    get<Status[]>(`${github}/statuses?per_page=100`, token),
  ]);
  return checks && statuses && verdict(checks.check_runs, statuses, since);
}

function verdictInputs() {
  const { GH_TOKEN, SINCE, GITHUB_REPOSITORY, BASE_SHA } = process.env;
  if (!GH_TOKEN || !SINCE || !BASE_SHA) throw new Error("Missing Codecov verdict inputs");
  return { token: GH_TOKEN, since: SINCE, repository: GITHUB_REPOSITORY, base: BASE_SHA };
}

function waitForVerdict(commits: string, sha: string) {
  const { token, since, repository, base } = verdictInputs();
  const github = `https://api.github.com/repos/${repository}/commits/${sha}`;
  const config = Bun.YAML.parse(readFileSync("codecov.yml", "utf8"));
  const changes = prSources(base, config.ignore);
  return waitFor(`Codecov results for ${sha}`, async () => {
    if (!(await githubVerdict(github, token, since))) return false;
    const report = await get<Report>(`${commits}/${sha}/`);
    if (!report || !projectPassed(report, sha, config.coverage.status.project.default.target)) return false;
    if (!changes.length) return true;
    const head = reportFiles(report, sha);
    return !!head && checkFiles(changes, head, commits, base);
  });
}

if (import.meta.main) {
  const { GITHUB_REPOSITORY, HEAD_SHA } = process.env;
  const [owner, repo] = GITHUB_REPOSITORY?.split("/") ?? [];
  if (!owner || !repo || !HEAD_SHA) throw new Error("Missing repository or commit SHA");
  const commits = `https://api.codecov.io/api/v2/github/${owner}/repos/${repo}/commits`;
  if (process.argv[2] === "uploads") await waitForUploads(`${commits}/${HEAD_SHA}/`);
  else if (process.argv[2] === "verdict") await waitForVerdict(commits, HEAD_SHA);
  else throw new Error("Expected uploads or verdict");
}
