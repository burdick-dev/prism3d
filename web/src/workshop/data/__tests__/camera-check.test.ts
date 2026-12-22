import { expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { checkCamera } from "../camera-check";

const route = "POST /api/printers/camera/test";
const testSaved = () => checkCamera({ source: "saved", printer_id: "1" }, new AbortController().signal);

test.each([
  ["no_frame", "no_frame"],
  ["unreachable", "unreachable"],
  ["certificate", "certificate"],
  ["unsupported", "unsupported"],
  ["unrecognized", "retry"],
] as const)("camera failure %s names its guidance and leaves out the server's detail", async (error, code) => {
  const detail = crypto.randomUUID();
  fakeApi({ [route]: { status: 502, body: { error, detail } } });
  const result = await testSaved();
  expect(result.code).toBe(code);
  expect(result.message).not.toContain(detail);
});

test("camera checks handle session loss, access refusal and network failure", async () => {
  const api = fakeApi({ [route]: { status: 401 } });
  expect((await testSaved()).code).toBe("signed_out");
  expect(api.navigations()).toHaveLength(1);
  api.route(route, { status: 403 });
  expect((await testSaved()).code).toBe("forbidden");
  api.route(route, { status: 500 });
  expect((await testSaved()).code).toBe("retry");
  api.route(route, () => Promise.reject(new Error("offline")));
  expect((await testSaved()).code).toBe("retry");
});

test("only a recognized format with valid frame measurements can succeed", async () => {
  const frame = { kind: "snapshot", width: 8, height: 8, bytes: 512, elapsed_ms: 0 };
  const api = fakeApi({ [route]: { body: frame } });
  expect(await testSaved()).toEqual({
    code: "received",
    message: "Snapshot frame received · 8 × 8 · 512 bytes JPEG · 0 ms",
  });
  for (const invalid of [{ kind: "unknown" }, { width: "private" }, { bytes: 0 }, { elapsed_ms: -1 }]) {
    api.route(route, { body: { ...frame, ...invalid } });
    expect((await testSaved()).code).toBe("retry");
  }
});
