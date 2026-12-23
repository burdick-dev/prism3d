import { expect, test } from "bun:test";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems } from "../../__tests__/items";
import { changeDesign, createDesign, type Design, type DesignChange, DesignError, getDesigns } from "../data/designs";

const path = "/api/projects/designs";
const scopeHeader = "X-Prism3D-Design-Scope";
const details = {
  title: "Hinge",
  stage: "testing",
  priority: "normal",
  notes: null,
  printer_type: "CoreXY",
  material: "PETG",
  source_url: "https://example.org/hinge",
} as const;
const design = { id: "first", status: "active", details, target: null } as const;
const queue = { scope: "owner", revision: "v+1", items: [design] };
const read = () => getDesigns(new AbortController().signal);

test("reads every page in manual order with the first profile and revision", async () => {
  const hidden: Design = { ...design, id: "second", status: "set_aside", target: { unavailable: true } };
  const linked: Design = { ...design, id: "third", status: "completed", target: { project_id: "p", snapshot_id: "s" } };
  const pages = [
    { ...queue, next: "a&b" },
    { ...queue, items: [hidden], next: "b" },
    { ...queue, items: [linked] },
  ];
  const api = fakeApi({ [`GET ${path}`]: () => ({ body: pages.shift() }) });

  expect(await read()).toEqual({ ...queue, items: [design, hidden, linked] });
  const requests = api.sent("GET", path);
  expect(requests.map(({ query }) => query)).toEqual(["", "?after=a%26b&revision=v%2B1", "?after=b&revision=v%2B1"]);
  expect(requests.map(({ headers }) => headers.get(scopeHeader))).toEqual([null, "owner", "owner"]);
});

async function failsWithoutLeaking(request: Promise<unknown>, status: number) {
  const error = await request.catch((reason: unknown) => reason);
  if (!(error instanceof DesignError)) throw new Error("Expected a design error");
  expect(error.status).toBe(status);
  expect(error.message).not.toContain("private data"); // allow-text-assert: proves the server's private detail is absent
}

test("discards partial results on a different profile, a stale page or a conflict without retrying", async () => {
  for (const [reply, status] of [
    [{ body: { ...queue, items: [], scope: "another" } }, 412],
    [{ body: { ...queue, items: [], revision: "changed" } }, 409],
    [{ status: 409 }, 409],
    [{ status: 412 }, 412],
    [{ status: 503 }, 503],
  ] as const) {
    const api = fakeApi({ [`GET ${path}`]: ({ query }) => (query ? reply : { body: { ...queue, next: "a" } }) });
    await failsWithoutLeaking(read(), status);
    expect(api.sent("GET", path)).toHaveLength(2);
  }
});

test("stops at a repeated cursor, even after intervening pages", async () => {
  const cursors = ["a", "b", "a"];
  const api = fakeApi({
    [`GET ${path}`]: () => ({
      body: { ...queue, items: [{ ...design, id: String(cursors.length) }], next: cursors.shift() },
    }),
  });
  await failsWithoutLeaking(read(), 0);
  expect(api.sent("GET", path)).toHaveLength(3);
});

test("accepts an empty queue but rejects a page larger than the API limit", async () => {
  const empty = { ...queue, items: [] };
  const api = fakeApi({ [`GET ${path}`]: { body: empty } });
  expect(await read()).toEqual(empty);
  const items = Array.from({ length: 101 }, (_, index) => ({ ...design, id: String(index) }));
  api.route(`GET ${path}`, { body: { ...queue, items } });
  await failsWithoutLeaking(read(), 0);
});

test("rejects malformed queues and duplicate designs instead of treating them as a partial or empty list", async () => {
  for (const body of [
    null,
    { ...queue, scope: undefined },
    { ...queue, revision: " " },
    { ...queue, next: null },
    { ...queue, items: {} },
    { ...queue, items: [design, design] },
  ]) {
    fakeApi({ [`GET ${path}`]: { body } });
    await failsWithoutLeaking(read(), 0);
  }
});

test("an older address stored as text on a later page does not block the rest of My Designs", async () => {
  const source_url = "https://example.org/old\uFEFFaddress";
  const saved = { ...design, id: "second", details: { ...details, source_url } };
  const api = fakeApi({
    [`GET ${path}`]: ({ query }) => ({ body: query ? { ...queue, items: [saved] } : { ...queue, next: "b" } }),
  });
  expect(await read()).toEqual({ ...queue, items: [design, saved] });
  await failsWithoutLeaking(createDesign(queue.scope, "new", saved.details), 422);
  expect(api.sent("POST", path)).toHaveLength(0);
});

test("rejects invalid details, unsafe URLs and ambiguous or redacted links with leaked IDs", async () => {
  for (const item of [
    null,
    { ...design, id: "" },
    { ...design, status: "ready" },
    { ...design, details: null },
    { ...design, details: { ...details, title: " " } },
    { ...design, details: { ...details, notes: 42 } },
    { ...design, details: { ...details, printer_type: undefined } },
    { ...design, details: { ...details, material: false } },
    { ...design, details: { ...details, priority: "toString" } },
    { ...design, details: { ...details, stage: "active" } },
    { ...design, details: { ...details, source_url: "javascript:alert(1)" } },
    { ...design, details: { ...details, source_url: "https://user@example.org" } },
    { ...design, target: { unavailable: true, project_id: "private data" } },
    { ...design, target: { model_id: "m" } },
    { ...design, target: { project_id: "p", revision_id: "" } },
    { ...design, target: { project_id: "p", model_id: "m", revision_id: "r" } },
  ]) {
    fakeApi({ [`GET ${path}`]: { body: { ...queue, items: [item] } } });
    await failsWithoutLeaking(read(), 0);
  }
});

test("sends a signed-out person back to this Projects address after login", async () => {
  window.history.replaceState(null, "", "/projects/?view=designs");
  const api = fakeApi({ [`GET ${path}`]: { status: 401, body: "private data" } });
  await failsWithoutLeaking(read(), 401);
  expect(api.navigations()).toEqual(["/login?next=%2Fprojects%2F%3Fview%3Ddesigns"]);
});

test("cancels an in-flight continuation with the caller's signal", async () => {
  const controller = new AbortController();
  fakeApi({
    [`GET ${path}`]: ({ query }) => {
      if (!query) return { body: { ...queue, next: "more" } };
      controller.abort();
      return { body: { ...queue, items: [] } };
    },
  });
  await failsWithoutLeaking(getDesigns(controller.signal), 0);
});

test.each([200, 201])("returns the confirmed design ID on %i and keeps the profile out of the body", async (status) => {
  const api = fakeApi({ [`POST ${path}`]: { status, body: { id: "saved" } } });
  expect(await createDesign("owner", "experiment", details)).toBe("saved");
  const [sent] = firstItems(api.sent("POST", path), 1);
  expect(sent.body).toEqual({ request_id: "experiment", details });
  expect(sent.headers.get(scopeHeader)).toBe("owner");
  expect(sent.headers.get("Content-Type")).toBe("application/json");
});

test("changes only the selected fields and binds each operation to the displayed queue", async () => {
  const changes: DesignChange[] = [
    { action: "edit", id: "first", details: { title: "Latch", material: null } },
    { action: "move", id: "first", before: null },
    { action: "link", id: "first", target: { project_id: "p", model_id: "m" } },
    { action: "link", id: "first", target: null },
    { action: "set_aside", id: "first" },
  ];
  for (const change of changes) {
    const api = fakeApi({ [`PUT ${path}`]: { body: { revision: "next" } } });
    await changeDesign(queue, change);
    const [sent] = firstItems(api.sent("PUT", path), 1);
    expect(sent.body).toEqual({ revision: "v+1", change });
    expect(sent.headers.get(scopeHeader)).toBe("owner");
    expect(sent.headers.get("Content-Type")).toBe("application/json");
  }
});

const remove = { action: "remove", id: "first" } as const;

test("does not confirm writes without an ID or a new revision and the expected success status", async () => {
  for (const reply of [{}, { body: { id: "" } }, { status: 202, body: { id: "maybe" } }]) {
    fakeApi({ [`POST ${path}`]: reply });
    await failsWithoutLeaking(createDesign("owner", "experiment", details), 0);
  }
  for (const reply of [
    { status: 204 },
    { body: { revision: "v+1" } },
    { body: { revision: 1 } },
    { status: 201, body: { revision: "v2" } },
  ]) {
    fakeApi({ [`PUT ${path}`]: reply });
    await failsWithoutLeaking(changeDesign(queue, remove), 0);
  }
});

test("keeps server and transport errors private and never retries an uncertain write", async () => {
  for (const status of [404, 409, 412, 413, 422, 500]) {
    fakeApi({ [`PUT ${path}`]: { status, body: { message: "private data" } } });
    await failsWithoutLeaking(changeDesign(queue, remove), status);
  }
  const api = fakeApi({
    [`POST ${path}`]: () => {
      throw new Error("private data");
    },
  });
  await failsWithoutLeaking(createDesign("owner", "experiment", details), 0);
  expect(api.sent("POST", path)).toHaveLength(1);
});

test("does not send an unscoped write or an unsafe source URL", async () => {
  const api = fakeApi();
  await failsWithoutLeaking(createDesign("", "experiment", details), 412);
  await failsWithoutLeaking(changeDesign({ ...queue, scope: "" }, remove), 412);
  const unsafe = { source_url: "https://user@example.org" };
  await failsWithoutLeaking(createDesign("owner", "experiment", { ...details, ...unsafe }), 422);
  await failsWithoutLeaking(changeDesign(queue, { action: "edit", id: "first", details: unsafe }), 422);
  expect(api.sent("POST", path)).toHaveLength(0);
  expect(api.sent("PUT", path)).toHaveLength(0);
});
