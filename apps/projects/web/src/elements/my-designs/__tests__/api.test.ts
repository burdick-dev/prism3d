import { afterEach, expect, test } from "bun:test";
import type { BrowserRuntime, ReadValue, Resource } from "@prism3d/shared/runtime";
import { designMutation, designsResource } from "../../../designs/api";
import type { Design, DesignChange } from "../../../designs/model";
import { referenceResource } from "../../../designs/references";
import { cleanup, clip, details, hinge, post, put, queue, read, requestAt, transport } from "./fixture";
import {
  capture,
  files,
  filesRead,
  part,
  project,
  projectRead,
  routes,
  snapshotsRead,
  target,
} from "./references-fixture";

afterEach(cleanup);

let reading = 0;

async function result<T>(runtime: BrowserRuntime, resource: Resource<T>) {
  const done = Promise.withResolvers<ReadValue<T>>();
  const watch = runtime.watch({ ...resource, key: [...resource.key, ++reading] }, (value) => {
    if (value.status !== "loading") done.resolve(value);
  });
  try {
    return await done.promise;
  } finally {
    watch.unsubscribe();
  }
}

const queueResource = designsResource("test", 0);
const load = (runtime: BrowserRuntime) => result(runtime, queueResource);

test("pages assemble into one ordered list and every continuation is fenced by scope and revision", async () => {
  const older: Design = { ...hinge, id: "old", status: "set_aside", target: { unavailable: true } };
  const api = transport({
    routes: {
      [read]: ({ query }) => {
        return !query ? { body: { ...queue([hinge], "v+1").body, next: "next+one" } } : queue([older, clip], "v+1");
      },
    },
  });
  expect(await load(api.runtime)).toEqual({ status: "ready", data: queue([hinge, older, clip], "v+1").body });
  const next = requestAt(api.sent("GET"), 1);
  expect(Object.fromEntries(new URLSearchParams(next.query))).toEqual({ after: "next+one", revision: "v+1" });
  expect(next.headers.get("X-Prism3D-Design-Scope")).toBe("ada");
});

test.each([
  { revision: "v2", scope: "ada", status: 409 },
  { revision: "v1", scope: "grace", status: 412 },
])(
  "a continuation with mismatched scope or revision fails with $status instead of mixing pages",
  async ({ revision, scope, status }) => {
    const api = transport({
      routes: {
        [read]: ({ query }) =>
          !query ? { body: { ...queue([hinge]).body, next: "next" } } : queue([clip], revision, scope),
      },
    });
    expect(await load(api.runtime)).toMatchObject({ status: "failed", data: undefined, error: { status } });
  },
);

test("a repeated continuation does not loop or disclose a partial queue", async () => {
  const api = transport({ routes: { [read]: () => ({ body: { ...queue([]).body, next: "repeat" } }) } });
  expect(await load(api.runtime)).toMatchObject({ status: "failed", data: undefined, error: { status: 0 } });
});

test.each([
  [hinge, hinge],
  [{ ...hinge, details: { ...details, priority: "toString" } }],
  [{ ...hinge, details: { ...details, source_url: "https://somebody@example.com/clip" } }],
  [{ ...hinge, details: { ...details, source_url: "javascript:alert(1)" } }],
  [{ ...hinge, target: { unavailable: true, project_id: "hidden" } }],
  [{ ...hinge, target: { project_id: "project", model_id: "model", revision_id: "rev" } }],
  Array.from({ length: 101 }, (_, index) => ({ ...hinge, id: String(index) })),
])("malformed design pages do not become an empty or partially valid list (%#)", async (...items) => {
  const api = transport({ routes: { [read]: queue<unknown>(items) } });
  expect(await load(api.runtime)).toMatchObject({ status: "failed", data: undefined, error: { status: 0 } });
});

test("an older stored address remains readable and cannot be introduced by a new write", async () => {
  const olderDetails = { ...details, source_url: "https://example.com/a b" };
  const older = { ...hinge, details: olderDetails };
  const api = transport({ items: [older] });
  expect(await load(api.runtime)).toEqual({ status: "ready", data: queue([older]).body });
  const output = await api.runtime.mutate(designMutation, {
    queue: queue([older]).body,
    change: { requestId: "new", details: olderDetails },
  });
  expect(output).toMatchObject({ status: "refused", error: { status: 422 } });
  expect(api.sent("POST")).toEqual([]);
});

test.each([200, 201])("a creation accepts a confirmed ID on HTTP %i without sending scope in JSON", async (status) => {
  const api = transport({ routes: { [post]: { status, body: { id: "saved" } } } });
  const change = { requestId: "experiment", details };
  expect(await api.runtime.mutate(designMutation, { queue: queue([]).body, change })).toEqual({
    status: "saved",
    id: "saved",
  });
  const sent = requestAt(api.sent("POST"));
  expect(sent.headers.get("X-Prism3D-Design-Scope")).toBe("ada");
  expect(sent.body).toEqual({ request_id: "experiment", details });
});

test.each([
  { action: "edit", id: "one", details: { material: "PETG" } },
  { action: "link", id: "one", target: null },
  { action: "move", id: "one", before: "two" },
  { action: "set_aside", id: "one" },
  { action: "resume", id: "one" },
  { action: "complete", id: "one" },
  { action: "reopen", id: "one" },
  { action: "remove", id: "one" },
] satisfies DesignChange[])("a $action write carries the exact personal revision", async (change) => {
  const api = transport();
  expect(await api.runtime.mutate(designMutation, { queue: queue([hinge]).body, change })).toEqual({
    status: "saved",
    id: "one",
  });
  const sent = requestAt(api.sent("PUT"));
  expect(sent.headers.get("X-Prism3D-Design-Scope")).toBe("ada");
  expect(sent.body).toEqual({ revision: "v1", change });
});

test.each([{ body: { revision: "v1" } }, { body: { revision: null } }, { status: 204 }])(
  "a write without an advanced confirmed revision cannot count as saved (%#)",
  async (reply) => {
    const api = transport({ routes: { [put]: reply } });
    const change = { action: "remove", id: "one" } as const;
    expect(await api.runtime.mutate(designMutation, { queue: queue([hinge]).body, change })).toMatchObject({
      status: "refused",
      error: { status: 0 },
    });
  },
);

test("a lost network response is unconfirmed and does not expose server error details", async () => {
  const api = transport({ routes: { [post]: () => Promise.reject(new Error("private data")) } });
  const change = { requestId: "experiment", details };
  const outcome = await api.runtime.mutate(designMutation, { queue: queue([]).body, change });
  expect(outcome).toMatchObject({ status: "refused", error: { status: 0 } });
  if (outcome.status !== "refused") throw new Error("Expected a refused write");
  expect(outcome.error.message).not.toContain("private data"); // allow-text-assert: private data must not leak
});

test("exact project links encode the ID and refuse a different project", async () => {
  const id = "desk/1";
  const encoded = "GET /api/projects/library/desk%2F1";
  const api = transport({ routes: { [encoded]: { body: { ...project, id } } } });
  const resource = referenceResource({ project_id: id });
  expect(await result(api.runtime, resource)).toEqual({
    status: "ready",
    data: { title: "Desk bracket", selection: "Desk bracket", label: "Project", href: "/library/desk%2F1" },
  });
  api.route(encoded, { body: project });
  expect(await result(api.runtime, resource)).toMatchObject({
    status: "failed",
    data: undefined,
    error: { status: 404 },
  });
});

test("an exact revision includes its own label and size, never the newer filename", async () => {
  const api = transport({ routes });
  const resource = referenceResource({ ...target, revision_id: "clip" });
  expect(await result(api.runtime, resource)).toEqual({
    status: "ready",
    data: {
      title: "Desk bracket",
      selection: "Clamp · clip.obj, revision 1 · 2 kB",
      label: "File revision",
      href: "/library/bracket#revision-clip",
    },
  });
  api.route(filesRead, { body: { ...files, files: [{ ...part, revisions: part.revisions.slice(1) }] } });
  expect(await result(api.runtime, resource)).toMatchObject({
    status: "failed",
    data: undefined,
    error: { status: 404 },
  });
});

test("a snapshot with mismatched identifiers is unavailable and malformed data is retryable", async () => {
  const api = transport({ routes });
  const resource = referenceResource({ ...target, snapshot_id: "fit" });
  const route = `${snapshotsRead}/fit`;
  api.route(route, { body: { ...capture, project_id: "other" } });
  expect(await result(api.runtime, resource)).toMatchObject({
    status: "failed",
    data: undefined,
    error: { status: 404 },
  });
  api.route(route, { body: { ...capture, files: [] } });
  const invalid = await result(api.runtime, resource);
  expect(invalid.status).toBe("failed");
  if (invalid.status !== "failed") throw new Error("Expected an invalid snapshot");
  expect(invalid.error).not.toHaveProperty("status");
  api.route(route, { body: capture });
  expect(await result(api.runtime, resource)).toEqual({
    status: "ready",
    data: {
      title: "Desk bracket",
      selection: "Test fit · clip.obj, revision 1",
      label: "Snapshot",
      href: "/library/bracket#snapshot-fit",
    },
  });
});

test("a failed reference read does not expose malformed project data", async () => {
  const api = transport({ routes: { ...routes, [projectRead]: { body: { ...project, title: " " } } } });
  expect(await result(api.runtime, referenceResource(target))).toMatchObject({ status: "failed", data: undefined });
});
