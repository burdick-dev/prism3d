import { expect, test } from "bun:test";
import { releaseFetch } from "../../src/release/transport";
import { fakeApi } from "./fake-api";

test.each([
  ["/api/printers/", "GET"],
  ["/api/printers/", "POST"],
  ["/api/printers/atlas", "POST"],
  ["/api/printers/atlas", "DELETE"],
  ["/api/printers/atlas/controls", "POST"],
  ["/api/printers/atlas/plate-cleared", "POST"],
])("an expired Workshop grant redirects the existing %s %s workflow to sign in", async (address, method) => {
  const path = address === "/api/printers/" ? "/api/printers" : address;
  const api = fakeApi({ [`${method} ${path}`]: { status: 401 } });
  const reply = await releaseFetch(address, { method });
  expect(reply.status).toBe(401);
  expect(api.navigations()).toEqual(["/login?next=%2F"]);
});

test.each(["/api/printers/prusa-connect", "/api/printers/prusa-connect/poll"])(
  "a rejected private operation (%s) leaves session recovery to the private workflow",
  async (path) => {
    const api = fakeApi({ [`POST ${path}`]: { status: 401 } });
    expect((await releaseFetch(path, { method: "POST" })).status).toBe(401);
    expect(api.navigations()).toEqual([]);
  },
);

test("Settings uses its existing access refresh without redirecting a section refusal", async () => {
  window.history.replaceState(null, "", "/settings");
  const api = fakeApi({ "PUT /api/printers/display-preference": { status: 401 } });
  const seen: Event[] = [];
  const record = (event: Event) => seen.push(event);
  window.addEventListener("prism3d:refresh-access", record);
  try {
    await releaseFetch("/api/printers/display-preference", { method: "PUT" });
    expect(seen).toHaveLength(1);
    expect(api.navigations()).toEqual([]);
  } finally {
    window.removeEventListener("prism3d:refresh-access", record);
  }
});

test("a prefixed access denial stays within the ingress host instead of opening the Workshop login", async () => {
  const host = document.documentElement;
  const prefix = "/api/hassio_ingress/fixture";
  host.dataset["filamentHost"] = "home-assistant";
  host.dataset["ingressPath"] = prefix;
  window.history.replaceState(null, "", `${prefix}/`);
  const api = fakeApi({ [`GET ${prefix}/api/printers`]: { status: 401 } });
  const denied: unknown[] = [];
  const record = (event: Event) => {
    if (event instanceof CustomEvent) denied.push(event.detail);
  };
  window.addEventListener("prism3d:ingress-denied", record);
  try {
    expect((await releaseFetch(`${prefix}/api/printers/`, {})).status).toBe(401);
    expect(denied).toEqual([401]);
    expect(api.navigations()).toEqual([]);
  } finally {
    window.removeEventListener("prism3d:ingress-denied", record);
    delete host.dataset["filamentHost"];
    delete host.dataset["ingressPath"];
    window.history.replaceState(null, "", "/");
  }
});
