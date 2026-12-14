import { afterEach, beforeEach, expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

type UploadStep = {
  name: string;
  run?: string;
  uses?: string;
  "continue-on-error"?: boolean;
};
type EvidenceWorkflow = {
  jobs: Record<string, { "continue-on-error"?: boolean; steps: UploadStep[] }>;
};

function workflowJob(file: string, job: string) {
  const workflow = resolve(import.meta.dir, "../../.github/workflows", file);
  return (Bun.YAML.parse(readFileSync(workflow, "utf8")) as EvidenceWorkflow).jobs[job];
}

const evidence = workflowJob("repowise-evidence.yml", "evidence");
const upload = evidence.steps.find((step) => step.name === "Upload runtime evidence to Repowise");
const action = "./.github/actions/upload-runtime-evidence";
const actionFile = resolve(import.meta.dir, "../..", action, "action.yml");
const { runs } = Bun.YAML.parse(readFileSync(actionFile, "utf8")) as { runs: { steps: UploadStep[] } };
const uploadScript = runs.steps[0]?.run;
if (!uploadScript) throw new Error("Missing Repowise upload script");

// Stub only the network boundary. Run the actual workflow shell and its real jq checks.
const mockCurl = `
curl() {
  case " $* " in
    *' https://oidc.invalid/?run=1&audience=repowise '*)
      printf '%s' "$OIDC_REPLY"
      return
      ;;
    *' https://api.repowise.dev/ci/evidence '*)
      touch "$UPLOAD_CALLED"
      if [[ " $* " != *" input_format=$INPUT_FORMAT "* ]]; then
        echo "the upload did not name the evidence format" >&2
        return 2
      fi
      if [[ " $* " != *" class=$CLASS "* ]]; then
        echo "the upload did not name the workload class" >&2
        return 2
      fi
      if [[ -n "$VALUE_KIND" && " $* " != *" value_kind=$VALUE_KIND "* ]] ||
         [[ -z "$VALUE_KIND" && " $* " == *" value_kind="* ]]; then
        echo "unexpected clock option" >&2
        return 2
      fi
      while (($#)); do
        if [[ "$1" == --output ]]; then
          printf '%s' "$UPLOAD_BODY" > "$2"
          printf '%s' "$UPLOAD_STATUS"
          return "$CURL_EXIT"
        fi
        shift
      done
      ;;
  esac
  echo "unexpected curl call" >&2
  return 1
}
`;

let root: string;
beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "repowise-evidence-"));
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

function runUpload(
  status: string,
  body: string,
  {
    profile = true,
    token = true,
    curlExit = 0,
    format = "collapsed",
    workloadClass = "entry_point",
    valueKind = "cpu",
  } = {},
) {
  const file = join(root, "profile");
  const called = join(root, "upload-called");
  if (profile) writeFileSync(file, "catalog::open 1\n");
  const result = Bun.spawnSync(["bash", "-e", "-o", "pipefail", "-c", `${mockCurl}\n${uploadScript}`], {
    env: {
      PATH: process.env.PATH,
      RUNNER_TEMP: root,
      EVIDENCE: file,
      INPUT_FORMAT: format,
      WORKLOAD: "filament-service check-catalog",
      CLASS: workloadClass,
      VALUE_KIND: valueKind,
      GITHUB_REPOSITORY: "burdick-dev/prism3d",
      GITHUB_SHA: "a".repeat(40),
      GITHUB_WORKSPACE: root,
      ACTIONS_ID_TOKEN_REQUEST_URL: "https://oidc.invalid/?run=1",
      ACTIONS_ID_TOKEN_REQUEST_TOKEN: "fixture-request-token",
      OIDC_REPLY: token ? '{"value":"fixture-token"}' : "{}",
      UPLOAD_STATUS: status,
      UPLOAD_BODY: body,
      CURL_EXIT: String(curlExit),
      UPLOAD_CALLED: called,
    },
  });
  return { code: result.exitCode, output: result.stdout.toString(), called: existsSync(called) };
}

test("GitHub does not ignore an upload failure", () => {
  expect(evidence["continue-on-error"] ?? false).toBe(false);
  expect(upload?.uses).toBe(action);
  expect(upload?.["continue-on-error"] ?? false).toBe(false);
});

test("the manual browser benchmark retains results before its optional upload", () => {
  const { steps } = workflowJob("web-benchmark.yml", "benchmark");
  const save = steps.findIndex((step) => step.name === "Save benchmark samples and summary");
  const uploadAt = steps.findIndex((step) => step.name === "Upload benchmark to Repowise");
  expect(save).toBeGreaterThanOrEqual(0);
  expect(uploadAt).toBeGreaterThan(save);
  expect(steps[uploadAt].uses).toBe(action);
  expect(steps[uploadAt]["continue-on-error"]).toBe(true);
});

test.each(["collapsed", "speedscope"])("HTTP 202 accepts an upload in %s format", (format) => {
  const body = '{"status":"accepted","details_url":"https://example.test/run"}';
  expect(runUpload("202", body, { format })).toEqual({ code: 0, output: `${body}\n`, called: true });
});

test("a benchmark uploads as a series without a profile clock", () => {
  const body = '{"status":"accepted","details_url":"https://example.test/benchmark"}';
  const result = runUpload("202", body, {
    format: "repowise-evidence-v1",
    workloadClass: "benchmark",
    valueKind: "",
  });
  expect(result).toEqual({ code: 0, output: `${body}\n`, called: true });
});

test("a curl transport failure fails even if it received an accepted response", () => {
  const result = runUpload("202", '{"status":"accepted"}', { curlExit: 18 });
  expect(result.code).toBe(1);
  expect(result.called).toBe(true);
  expect(result.output).toContain("evidence request failed (HTTP 202)");
});

test.each([
  { status: "502", body: '{"status":"error","request_id":"fixture-request"}' },
  { status: "200", body: '{"status":"accepted"}' },
  { status: "202", body: '{"status":"refused"}' },
  { status: "202", body: "not JSON" },
  { status: "202", body: '{"status":"accepted"}\n{"status":"accepted"}' },
])("HTTP $status with $body does not count as accepted", ({ status, body }) => {
  const result = runUpload(status, body);
  expect(result.code).toBe(1);
  expect(result.called).toBe(true);
  expect(result.output).toContain(`evidence was not accepted (HTTP ${status})`);
  expect(result.output).toContain(JSON.stringify(body));
});

test("a missing profile fails without trying to upload", () => {
  const result = runUpload("202", '{"status":"accepted"}', { profile: false });
  expect(result.code).toBe(1);
  expect(result.called).toBe(false);
  expect(result.output).toContain("no evidence file");
});

test("a missing OIDC token fails without trying to upload", () => {
  const result = runUpload("202", '{"status":"accepted"}', { token: false });
  expect(result.code).toBe(1);
  expect(result.called).toBe(false);
  expect(result.output).toContain("could not obtain a GitHub OIDC token");
});
