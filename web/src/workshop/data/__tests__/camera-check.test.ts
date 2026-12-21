import { expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { checkCamera } from "../camera-check";

const route = "POST /api/printers/camera/test";
const testSaved = () => checkCamera({ source: "saved", printer_id: "1" }, new AbortController().signal);

test.each([
  ["no_frame", /No usable frame.*format/],
  ["unreachable", /unreachable.*network/],
  ["certificate", /certificate.*serial/],
  ["unsupported", /Unsupported.*JPEG/],
  ["unrecognized", /try again/],
] as const)("camera failure %s gives safe guidance", async (error, guidance) => {
  const detail = crypto.randomUUID();
  fakeApi({ [route]: { status: 502, body: { error, detail } } });
  const result = await testSaved();
  expect(result).toMatch(guidance);
  expect(result).not.toContain(detail);
});

test("camera checks handle session loss, access refusal and network failure", async () => {
  const api = fakeApi({ [route]: { status: 401 } });
  expect(await testSaved()).toContain("Sign in again");
  expect(api.navigations()).toHaveLength(1);
  api.route(route, { status: 403 });
  expect(await testSaved()).toContain("administrator");
  api.route(route, { status: 500 });
  expect(await testSaved()).toContain("try again");
  api.route(route, () => Promise.reject(new Error("offline")));
  expect(await testSaved()).toContain("try again");
});

test("only a recognized format with valid frame measurements can succeed", async () => {
  const frame = { kind: "snapshot", width: 8, height: 8, bytes: 512, elapsed_ms: 0 };
  const api = fakeApi({ [route]: { body: frame } });
  expect(await testSaved()).toContain("512 bytes JPEG");
  for (const invalid of [{ kind: "unknown" }, { width: "private" }, { bytes: 0 }, { elapsed_ms: -1 }]) {
    api.route(route, { body: { ...frame, ...invalid } });
    expect(await testSaved()).toContain("try again");
  }
});
