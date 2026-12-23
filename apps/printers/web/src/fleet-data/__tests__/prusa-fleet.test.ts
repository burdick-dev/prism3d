import { expect, test } from "bun:test";
import { type Access, BrowserRuntime, type RequestContext } from "@prism3d/shared/runtime";
import { postPrusaAction, prusaAction, prusaFleetResource } from "../prusa-fleet";
import { buddy, cloud } from "./prusa-fixture";
import { observe } from "./runtime-fixture";

const admin: Access = { role: "admin", profile: "fixture-admin", version: 1 };
const member: Access = { role: "member", profile: "fixture-member", version: 1, printer_ids: [] };
const url = "/api/printers/prusa-connect";

function documentRuntime(fetch: (url: string, init: RequestInit) => Promise<Response>, access: Access = admin) {
  const runtime = new BrowserRuntime({ installed: [{ id: "printers", apiBase: "/api/printers/" }], fetch });
  runtime.setSession({ epoch: 1, access });
  return runtime;
}

test("a guest sees no private roster and makes no Connect request", async () => {
  const runtime = documentRuntime(
    async () => {
      throw new Error("Guest must not contact Connect");
    },
    { role: "guest" },
  );
  const result = observe(runtime, prusaFleetResource);
  try {
    expect(await result.when((value) => value.status !== "loading")).toEqual({ status: "ready", data: null });
  } finally {
    runtime.setSession(null);
  }
});

test.each([401, 404, 503])("a private roster distinguishes hidden account data from an outage: %i", async (status) => {
  const runtime = documentRuntime(async () => new Response(null, { status }), member);
  const result = observe(runtime, prusaFleetResource);
  try {
    const answer = await result.when((value) => value.status !== "loading");
    if (status === 503) {
      expect(answer).toMatchObject({ status: "failed", data: undefined });
    } else {
      expect(answer).toEqual({ status: "ready", data: null });
    }
  } finally {
    runtime.setSession(null);
  }
});

test.each([
  [],
  { printers: [null] },
  { printers: [{ ...cloud, checked_at: "not a date" }] },
  { printers: [{ ...cloud, local_revision: undefined }] },
  { printers: [{ ...cloud, camera: buddy, can_manage_camera: false }] },
  { printers: [{ ...cloud, camera: { ...buddy, id: "broken" }, can_manage_camera: true }] },
  { printers: [{ ...cloud, telemetry: "unknown" }] },
  { printers: [{ ...cloud, telemetry: { firmware: 6, bed_target_temperature_c: 50 } }] },
  { printers: [{ ...cloud, telemetry: { bed_target_temperature_c: "50°" } }] },
])("invalid roster, binding or telemetry cannot publish a private printer: %#", async (body) => {
  const runtime = documentRuntime(async () => Response.json(body));
  const result = observe(runtime, prusaFleetResource);
  try {
    expect(await result.when((value) => value.status !== "loading")).toMatchObject({
      status: "failed",
      data: undefined,
    });
  } finally {
    runtime.setSession(null);
  }
});

test("the authorized roster can contain a verified private camera and a linked row not yet synchronized", async () => {
  const payload = [
    { ...cloud, camera: buddy, can_manage_camera: true },
    {
      ...cloud,
      checked_at: null,
      observed_at: null,
      telemetry: null,
      online: null,
      state: null,
      model: null,
      location: null,
    },
  ];
  const runtime = documentRuntime(async (path, init) => {
    expect(path).toBe(url);
    expect(init.redirect).toBe("error");
    return Response.json({ printers: payload });
  });
  const result = observe(runtime, prusaFleetResource);
  try {
    expect(await result.when((value) => value.status !== "loading")).toEqual({ status: "ready", data: payload });
  } finally {
    runtime.setSession(null);
  }
});

const scope = { id: cloud.id, account_id: cloud.account_id, revision: cloud.revision };

test("editing and unlinking a personal binding send just the scoped target and refresh the private roster", async () => {
  let current = [cloud];
  const edit = { name: "New private label", location: null, cloud_snapshots: false };
  const runtime = documentRuntime(async (path, init) => {
    if (path === url) return Response.json({ printers: current });
    expect(init.method).toBe("POST");
    expect(init.redirect).toBe("error");
    const body: unknown = JSON.parse(typeof init.body === "string" ? init.body : "null");
    if (path === `${url}/edit`) {
      expect(body).toEqual({ ...scope, ...edit });
      current = [{ ...cloud, ...edit }];
    } else {
      expect(path).toBe(`${url}/remove`);
      expect(body).toEqual(scope);
      current = [];
    }
    return new Response(null, { status: 204 });
  });
  const list = observe(runtime, prusaFleetResource);
  try {
    await list.when((answer) => answer.status === "ready");
    expect(await runtime.mutate(prusaAction, { target: cloud, action: edit })).toBe(204);
    await list.when((answer) => answer.status === "ready" && answer.data?.[0]?.name === edit.name);
    expect(await runtime.mutate(prusaAction, { target: cloud, action: "remove" })).toBe(204);
    expect(await list.when((answer) => answer.status === "ready" && answer.data?.length === 0)).toEqual({
      status: "ready",
      data: [],
    });
  } finally {
    runtime.setSession(null);
  }
});

test("snapshot is an explicit scoped POST and does not refresh the private roster", async () => {
  let rosterReads = 0;
  const runtime = documentRuntime(async (path, init) => {
    if (path === url) {
      rosterReads += 1;
      return Response.json({ printers: [cloud] });
    }
    expect(path).toBe(`${url}/snapshot`);
    expect(init.method).toBe("POST");
    expect(JSON.parse(typeof init.body === "string" ? init.body : "null")).toEqual(scope);
    return new Response(null, { status: 410 });
  });
  const list = observe(runtime, prusaFleetResource);
  try {
    await list.when((answer) => answer.status === "ready");
    expect(await runtime.mutate(prusaAction, { target: cloud, action: "snapshot" })).toBe(410);
    expect(rosterReads).toBe(1);
  } finally {
    runtime.setSession(null);
  }
});

test("the image request passes its cancellation signal and returns the original response", async () => {
  const abort = new AbortController();
  const response = new Response("fixture photo", { headers: { "Content-Type": "image/jpeg" } });
  const context: RequestContext = {
    session: { epoch: 1, access: admin },
    signal: new AbortController().signal,
    request: async (path, init) => {
      expect(path).toBe("prusa-connect/snapshot");
      expect(init?.signal).toBe(abort.signal);
      return response;
    },
  };
  expect(await postPrusaAction({ target: cloud, action: "snapshot" }, context, abort.signal)).toBe(response);
});
