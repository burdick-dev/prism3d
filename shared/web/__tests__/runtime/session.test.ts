import { expect, test } from "bun:test";
import { BrowserRuntime, readAccess } from "../../src/runtime";
import { fixture, reader, record } from "./fixture";

const ingress = "/api/hassio_ingress/fixture";

test("the access adapter reads verified grants from the ingress-prefixed permission preview", async () => {
  const { signal } = new AbortController();
  expect(
    await readAccess(ingress, signal, {
      fetch: async (url, init) => {
        expect(url).toBe(`${ingress}/api/session/permissions`);
        expect(init).toEqual({ cache: "no-store", credentials: "same-origin", signal });
        return Response.json({ role: "member", profile: "member-id", version: 2, printer_ids: ["west", "east"] });
      },
    }),
  ).toEqual({ access: { role: "member", profile: "member-id", version: 2, printer_ids: ["east", "west"] } });
});

test("a valid guest is distinct from a signed-out or denied protected preview", async () => {
  const { signal } = new AbortController();
  const guest = async () => Response.json({ role: "guest" });
  expect(await readAccess("", signal, { fetch: guest })).toEqual({ access: { role: "guest" } });
  expect(await readAccess("", signal, { fetch: guest, requireProfile: true })).toEqual({ status: 401 });
  expect(await readAccess(ingress, signal, { fetch: guest })).toEqual({ status: 401 });
  for (const status of [401, 403] as const) {
    expect(await readAccess(ingress, signal, { fetch: async () => new Response(null, { status }) })).toEqual({
      status,
    });
  }
});

test("admin and unscoped member grants preserve their wire shape", async () => {
  const { signal } = new AbortController();
  const admin = { role: "admin", profile: "owner-id", version: 0 } as const;
  const member = { role: "member", profile: "member-id", version: 1, printer_ids: null } as const;
  for (const access of [admin, member]) {
    expect(await readAccess("", signal, { fetch: async () => Response.json(access) })).toEqual({ access });
  }
});

test("bad or unavailable access previews never grant access", async () => {
  const { signal } = new AbortController();
  for (const data of [
    null,
    "guest",
    {},
    { role: "admin", profile: "" },
    { role: "admin", profile: "a", version: 0.5 },
    { role: "member", profile: "m", version: 0 },
    { role: "member", profile: "m", version: 0, printer_ids: [1] },
  ]) {
    expect(await readAccess("", signal, { fetch: async () => Response.json(data) })).toEqual({ status: 503 });
  }
  expect(await readAccess("", signal, { fetch: async () => new Response(null, { status: 502 }) })).toEqual({
    status: 503,
  });
  expect(
    await readAccess("", signal, {
      fetch: async () => {
        throw new TypeError("offline");
      },
    }),
  ).toEqual({ status: 503 });
});

test("an abandoned permission preview cannot publish a late success", async () => {
  const abort = new AbortController();
  const answer = Promise.withResolvers<Response>();
  const result = readAccess("", abort.signal, { fetch: () => answer.promise });
  abort.abort();
  answer.resolve(Response.json({ role: "guest" }));
  await expect(result).rejects.toHaveProperty("name", "AbortError");
});

test("installed paths cannot route outside the owning app or the ingress prefix", async () => {
  for (const ingressPath of ["//foreign.test", "relative", "/a/../b", "/bad?query", "/bad\\path"]) {
    expect(() => new BrowserRuntime({ installed: [], ingressPath })).toThrow(TypeError);
  }
  const duplicate = { id: "inventory", apiBase: "/api/inventory" };
  expect(() => new BrowserRuntime({ installed: [duplicate, duplicate] })).toThrow(TypeError);

  const { runtime, http } = fixture({ ingressPath: ingress });
  for (const path of [
    "../machines",
    "%2e%2e/machines",
    "//other.test",
    "https://elsewhere.test",
    "/api/inventory/x",
    "x#y",
  ]) {
    const shown = reader(runtime, {
      ...record(path),
      read: async ({ request }) => (await request(path)).json(),
    });
    expect(await shown.until((value) => value.status === "failed")).toEqual({
      status: "failed",
      data: undefined,
      error: expect.any(TypeError),
    });
  }
  expect(http.seen).toHaveLength(0);
});
