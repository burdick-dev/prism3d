import { expect, test } from "bun:test";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems } from "../../__tests__/items";
import { recoverGroup } from "../data/import-receipt";

const path = "/api/projects/library/receipts/attempt";
const scope = "X-Prism3D-Import-Scope";
const plan = {
  import_id: "attempt",
  destination: { type: "existing" as const, project_id: "bracket" },
  entries: [{ id: "inbox" }, { id: "mesh", member: "parts/clip.stl" }],
};
const first = { id: "inbox", file_id: "a", revision_id: "one" };
const second = {
  id: "mesh",
  file_id: "b",
  revision_id: "two",
  member: "parts/clip.stl",
  bundle_sha256: "a".repeat(64),
};
const receipt = { project_id: "bracket", entries: [first, second] };

test("group recovery reads the ordered receipt without resending files or Inbox details", async () => {
  const api = fakeApi({ [`GET ${path}`]: { body: receipt } });
  expect(await recoverGroup(plan, "writer")).toEqual(receipt);
  const [request] = firstItems(api.sent("GET", path), 1);
  expect(request.headers.get(scope)).toBe("writer");
  expect(request.body).toBeUndefined();
  expect(request.query).toBe("");
  api.route(`GET ${path}`, { status: 404, headers: { [scope]: "writer" } });
  expect(await recoverGroup(plan, "writer")).toBeNull();
  expect(api.sent("POST", "/api/projects/library/grouped")).toHaveLength(0);
  expect(api.sent("POST", "/api/projects/library")).toHaveLength(0);
});

test("missing access, malformed, partial or mismatched receipts never confirm a group", async () => {
  const api = fakeApi();
  for (const reply of [
    { status: 404 },
    { status: 412 },
    { body: { id: "legacy" } },
    { body: { ...receipt, project_id: "another" } },
    { body: { ...receipt, entries: [first] } },
    { body: { ...receipt, entries: [second, first] } },
    { body: { ...receipt, entries: [first, { ...second, member: "wrong" }] } },
    { body: { ...receipt, entries: [first, { ...second, revision_id: "" }] } },
    { body: { ...receipt, entries: [first, { ...second, bundle_sha256: null }] } },
  ]) {
    api.route(`GET ${path}`, reply);
    await expect(recoverGroup(plan, "writer")).rejects.toThrow();
  }
});
