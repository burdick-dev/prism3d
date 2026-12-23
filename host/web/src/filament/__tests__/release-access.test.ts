import { afterEach, expect, test } from "bun:test";
import { BrowserRuntime } from "@prism3d/shared/runtime";
import { fakeApi, resetFakeApi } from "../../../../../shared/web/__tests__/fake-api";
import { accessTransport, type FailureStatus, trackAccess } from "../../release-access";

const member = { role: "member", profile: "ada", version: 0, printer_ids: null } as const;
const prefix = "/api/hassio_ingress/opaque";
const permissions = "/api/session/permissions";
const disposals: (() => void)[] = [];
const settle = () => new Promise<void>((done) => setImmediate(done));

afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  delete document.documentElement.dataset["filamentHost"];
  delete document.documentElement.dataset["ingressPath"];
  resetFakeApi();
});

function ingress(path: string) {
  document.documentElement.dataset["filamentHost"] = "home-assistant";
  document.documentElement.dataset["ingressPath"] = prefix;
  window.history.replaceState(null, "", `${prefix}${path}`);
}

function guard(requireProfile = false) {
  const runtime = new BrowserRuntime({ installed: [] });
  const failed: FailureStatus[] = [];
  let refresh = () => {};
  const tracked = trackAccess(
    runtime,
    {
      show() {},
      failed(status, retry) {
        failed.push(status);
        refresh = retry;
      },
    },
    requireProfile,
  );
  disposals.push(tracked.dispose);
  return { runtime, failed, deny: tracked.deny, retry: () => refresh() };
}

test("Settings requires a verified profile and preserves the full local bookmark", async () => {
  const next = "/settings?category=filament#clients";
  window.history.replaceState(null, "", next);
  const api = fakeApi({ [`GET ${permissions}`]: { body: { role: "guest" } } });
  const { runtime, failed } = guard(true);
  await settle();
  expect(failed).toEqual([401]);
  expect(runtime.session).toBeNull();
  expect(api.navigations()).toEqual([`/login?next=${encodeURIComponent(next)}`]);
});

test.each(["GET", "POST", "DELETE"])(
  "a local Settings %s refusal rechecks the session, then returns to the exact bookmark if expired",
  async (method) => {
    const next = "/settings?category=filament#clients";
    const endpoint = "/api/filament/spoolman/addresses";
    window.history.replaceState(null, "", next);
    const permissionsRoute = `GET ${permissions}`;
    const api = fakeApi({ [permissionsRoute]: { body: member }, [`${method} ${endpoint}`]: { status: 401 } });
    const { runtime, failed, deny } = guard(true);
    await settle();
    const transport = accessTransport(deny, () => runtime.session?.access);
    expect((await transport(endpoint, { method })).status).toBe(401);
    await settle();
    expect(runtime.session?.access).toEqual(member);
    expect(api.navigations()).toEqual([]);

    api.route(permissionsRoute, { status: 401 });
    expect((await transport(endpoint, { method })).status).toBe(401);
    await settle();
    expect(runtime.session).toBeNull();
    expect(failed).toEqual([401]);
    expect(api.navigations()).toEqual([`/login?next=${encodeURIComponent(next)}`]);
  },
);

test("ingress retries the permissions check without a local sign-in and drops old reads on denial", async () => {
  ingress("/filament/spools/K7Q2M?from=label");
  const path = `GET ${prefix}${permissions}`;
  const api = fakeApi({ [path]: { status: 503 } });
  const { runtime, failed, retry, deny } = guard();
  await settle();
  expect(failed).toEqual([503]);
  expect(runtime.session).toBeNull();
  api.route(path, { body: member });
  retry();
  await settle();
  expect(runtime.session?.access).toEqual(member);
  deny(403);
  expect(runtime.session).toBeNull();
  expect(failed).toEqual([503, 403]);
  expect(api.navigations()).toEqual([]);
});

test("a denied ingress request overtakes a pending recheck rather than reviving its profile", async () => {
  ingress("/settings");
  const path = `GET ${prefix}${permissions}`;
  const api = fakeApi({ [path]: { body: member } });
  const { runtime, failed, deny } = guard();
  await settle();
  expect(runtime.session?.access).toEqual(member);
  const pending = Promise.withResolvers<{ body: typeof member }>();
  api.route(path, () => pending.promise);
  window.dispatchEvent(new Event("focus"));
  expect(api.sent("GET", `${prefix}${permissions}`)).toHaveLength(2);
  deny(401);
  pending.resolve({ body: member });
  await settle();
  expect(runtime.session).toBeNull();
  expect(failed).toEqual([401]);
});

test("a verified ingress profile is a request precondition; ordinary errors are not access loss", async () => {
  ingress("/filament/spools");
  const shelf = `${prefix}/api/filament/spools`;
  const api = fakeApi({ [`GET ${shelf}`]: { status: 403 } });
  const denied: FailureStatus[] = [];
  const transport = accessTransport(
    (status) => denied.push(status),
    () => member,
  );
  expect((await transport(shelf, {})).status).toBe(403);
  expect(api.sent("GET", shelf)[0]?.headers.get("X-Filament-If-Profile")).toBe("ada");
  expect(denied).toEqual([]);
  api.route(`GET ${shelf}`, { status: 503, headers: { "X-Filament-Access": "denied" } });
  await transport(shelf, {});
  expect(denied).toEqual([503]);
});

test("a temporary local access outage resumes the same verified visit only after retry", async () => {
  const path = `GET ${permissions}`;
  const api = fakeApi({ [path]: { body: member } });
  const { failed, retry, runtime } = guard();
  await settle();
  const before = runtime.session;
  expect(before?.access).toEqual(member);
  api.route(path, { status: 503 });
  window.dispatchEvent(new Event("focus"));
  await settle();
  expect(failed).toEqual([503]);
  expect(runtime.session).toBe(before);
  api.route(path, { body: member });
  retry();
  await settle();
  expect(runtime.session).toBe(before);
  expect(api.navigations()).toEqual([]);
});

test("a verified identity replacement discards the old session and reloads the protected visit", async () => {
  const path = `GET ${permissions}`;
  const api = fakeApi({ [path]: { body: member } });
  const { runtime } = guard();
  await settle();
  const reload = window.location.reload;
  let reloaded = false;
  window.location.reload = () => {
    reloaded = true;
  };
  try {
    api.route(path, { body: { ...member, profile: "grace" } });
    window.dispatchEvent(new Event("focus"));
    await settle();
    expect(runtime.session).toBeNull();
    expect(reloaded).toBe(true);
  } finally {
    window.location.reload = reload;
  }
});
