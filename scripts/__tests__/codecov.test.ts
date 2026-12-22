import { expect, test } from "bun:test";
import { projectPassed, reportFiles, uploadsReady, waitFor, verdict } from "../codecov";

const uploaded = { upload_type: "uploaded", state: "merged", flags: ["rust"], name: "123-2-rust" };
const web = { ...uploaded, flags: ["web"], name: "123-2-web" };

test("wait for every selected flag to merge on this run attempt, not just queue", () => {
  const ready = (other: typeof web) => uploadsReady([uploaded, other], ["rust", "web"], "123-2");
  expect(ready(web)).toBe(true);
  expect(ready({ ...web, state: "pending" })).toBe(false);
  expect(ready({ ...web, name: "123-1-web" })).toBe(false);
  expect(ready({ ...web, upload_type: "carriedforward" })).toBe(false);
  expect(uploadsReady([web], ["web"], "123-2")).toBe(true);
  expect(uploadsReady([], [], "123-2")).toBe(false);
});

const since = "2026-12-19T20:43:44Z";
const check = {
  name: "codecov/patch",
  app: { id: 254 },
  status: "completed",
  conclusion: "success",
  completed_at: "2026-12-19T20:44:47Z",
};
const status = {
  context: "codecov/patch",
  creator: { id: 22429695 },
  state: "success",
  updated_at: check.completed_at,
};

test("accepts a fresh Codecov check or commit status on the queried SHA", () => {
  expect(verdict([check], [], since)).toBe(true);
  expect(verdict([], [status], since)).toBe(true);
  expect(verdict([{ ...check, app: { id: 1 } }], [{ ...status, creator: { id: 1 } }], since)).toBe(false);
  expect(verdict([], [{ ...status, updated_at: "2026-12-19T20:00:00Z" }], since)).toBe(false);
  expect(verdict([{ ...check, completed_at: since }], [{ ...status, updated_at: since }], since)).toBe(false);
  expect(verdict([{ ...check, status: "in_progress", completed_at: null }], [], since)).toBe(false);
  expect(verdict([], [{ ...status, state: "pending" }], since)).toBe(false);
});

test("does not mask a failing result with an earlier success", () => {
  expect(() => verdict([{ ...check, conclusion: "failure" }], [], since)).toThrow("codecov/patch");
  expect(() => verdict([], [{ ...status, state: "error" }, status], since)).toThrow("codecov/patch");
  expect(() => verdict([check], [{ ...status, context: "codecov/project", state: "failure" }], since)).toThrow(
    "codecov/project",
  );
});

test("checks the exact head's completed project totals without rounding up", () => {
  const report = { commitid: "head", state: "complete", totals: { hits: 9500, lines: 10000 } };
  expect(projectPassed(report, "head", "95%")).toBe(true);
  expect(projectPassed(report, "other", "95%")).toBe(false);
  expect(projectPassed({ ...report, state: "pending" }, "head", "95%")).toBe(false);
  expect(() => projectPassed({ ...report, totals: { hits: 9499, lines: 10000 } }, "head", "95%")).toThrow("95%");
  expect(() => projectPassed({ ...report, totals: { hits: 0, lines: 0 } }, "head", "95%")).toThrow();
  expect(() => projectPassed({ ...report, totals: { hits: 101, lines: 100 } }, "head", "95%")).toThrow();
});

test("only use complete per-file evidence for the requested commit", () => {
  const totals = { hits: 92, lines: 100 };
  const files = [{ name: "web/src/view.ts", totals }];
  const report = { commitid: "base", state: "complete", totals, report: { files } };
  expect(reportFiles(report, "base")).toEqual(files);
  expect(reportFiles(report, "head")).toBeNull();
  expect(reportFiles({ ...report, state: "pending" }, "base")).toBeNull();
  expect(() => reportFiles({ ...report, report: { files: [] } }, "base")).toThrow("Missing Codecov file report");
});

test("a missing verdict times out rather than passing", async () => {
  await expect(waitFor("patch", async () => false, 0)).rejects.toThrow("patch");
});
