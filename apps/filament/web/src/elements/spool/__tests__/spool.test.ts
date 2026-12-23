import { afterEach, expect, test } from "bun:test";
import { BrowserRuntime, type FetchApi, installRuntime } from "@prism3d/shared/runtime";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { spoolResource } from "../../../spool-resource";
import { element } from "../spool";

customElements.define("filament-spool-fixture", element);

const code = "K7Q2M";
const other = "B3XR9";
const member = { epoch: 1, access: { role: "member", profile: "fixture", version: 1, printer_ids: null } } as const;
const runtimes = new Set<BrowserRuntime>();
afterEach(() => {
  document.body.replaceChildren();
  for (const runtime of runtimes) runtime.setSession(null);
  runtimes.clear();
});

function fixture(fetch: FetchApi, installed = true) {
  const source = Object.assign(new EventTarget(), { close() {} });
  const runtime = new BrowserRuntime({
    installed: installed ? [{ id: "filament", apiBase: "/api/filament/" }] : [],
    fetch,
    openChanges: () => source,
  });
  runtimes.add(runtime);
  runtime.setSession(member);
  return {
    runtime,
    open: () => source.dispatchEvent(new Event("open")),
    drop: () => source.dispatchEvent(new Event("error")),
    change: (kind: string, data: string) => source.dispatchEvent(new MessageEvent(kind, { data })),
  };
}

function mount(runtime: BrowserRuntime | undefined, id = code, view?: "weight") {
  const shown = new element();
  shown.setAttribute("spool-code", id);
  shown.runtime = runtime;
  if (view) shown.setAttribute("view", view);
  document.body.append(shown);
  return shown;
}

function answer(grams: number, id = code, color: object | null = { name: "Orange" }, archived: string | null = null) {
  return Response.json({ code: id, color, remaining_grams: grams, starting_grams: 1000, archived_at: archived });
}

const status = (code: number) => new Response(null, { status: code });
const remaining = () => screen.getByLabelText("Remaining weight").getAttribute("value");

test("shows the named spool with its label destination and remaining weight", async () => {
  const { runtime } = fixture(async () => answer(799.6));
  const shown = mount(runtime, "k7q2m");
  expect((await screen.findByRole("link", { name: "Open spool →" })).getAttribute("href")).toBe(
    "/filament/spools/K7Q2M",
  );
  expect(remaining()).toBe("799.6");
  expect(screen.getByLabelText("Remaining weight").textContent).toBe("800 g");
  expect(shown.shadowRoot).toBeNull();
});

test("uses the same stock reading in the existing Weight panel without a link back to itself", async () => {
  const { runtime } = fixture(async () => answer(640, code, null));
  mount(runtime, code, "weight");
  await screen.findByLabelText("Remaining weight");
  expect(remaining()).toBe("640");
  expect(screen.queryByRole("link")).toBeNull();
});

test("Weight and the inventory details share one verified spool request", async () => {
  const requests: string[] = [];
  const pending = Promise.withResolvers<Response>();
  const { runtime } = fixture((url) => {
    requests.push(url);
    return pending.promise;
  });
  const detail = runtime.watch(spoolResource(code), () => {});
  mount(runtime, code, "weight");
  await screen.findByRole("status", { name: "Loading spool" });
  pending.resolve(answer(265, code, null, "2026-01-20"));
  await waitFor(() => expect(remaining()).toBe("265"));
  expect(requests).toEqual(["/api/filament/spools/K7Q2M"]);
  detail.unsubscribe();
});

test("uses the document runtime and sends the verified profile precondition", async () => {
  const usedProfile = Promise.withResolvers<string | null>();
  const runtime = installRuntime(document.implementation.createHTMLDocument(), {
    installed: [{ id: "filament", apiBase: "/api/filament/" }],
    ingressPath: "/api/hassio_ingress/fixture",
    fetch: async (url, init) => {
      expect(url).toBe("/api/hassio_ingress/fixture/api/filament/spools/K7Q2M");
      usedProfile.resolve(new Headers(init.headers).get("X-Filament-If-Profile"));
      return answer(802);
    },
  });
  runtimes.add(runtime);
  runtime.setSession(member);
  mount(runtime);
  await screen.findByRole("link", { name: "Open spool →" });
  expect(await usedProfile.promise).toBe("fixture");
});

test("does not treat a pending or missing spool as a known record", async () => {
  const reply = Promise.withResolvers<Response>();
  const { runtime } = fixture(() => reply.promise);
  mount(runtime);
  await screen.findByRole("status", { name: "Loading spool" });
  reply.resolve(status(404));
  await screen.findByRole("status", { name: "Spool not found" });
  expect(screen.queryByRole("link")).toBeNull();
});

test("without a spool code there is no stock to display or request", async () => {
  const requested: string[] = [];
  const { runtime } = fixture(async (url) => {
    requested.push(url);
    return answer(700);
  });
  mount(runtime, "");
  await screen.findByRole("status", { name: "Spool not found" });
  expect(screen.queryByLabelText("Remaining weight")).toBeNull();
  expect(requested).toEqual([]);
});

test("an uninstalled Filament makes no request and does not look like an empty slot", async () => {
  const sent: string[] = [];
  const { runtime } = fixture(async (url) => {
    sent.push(url);
    return status(404);
  }, false);
  mount(runtime);
  await screen.findByRole("status", { name: "Filament not installed" });
  expect(screen.queryByRole("status", { name: "Spool not found" })).toBeNull();
  expect(sent).toEqual([]);
});

test("failed reads can be retried without inventing a spool", async () => {
  let response = status(503);
  const { runtime } = fixture(async () => response);
  mount(runtime);
  await screen.findByRole("alert", { name: "Spool unavailable" });
  expect(screen.queryByRole("link")).toBeNull();
  response = answer(365, code, null);
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(remaining()).toBe("365"));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a server denial removes the previously admitted spool", async () => {
  let response = answer(640);
  const { runtime, change } = fixture(async () => response.clone());
  mount(runtime);
  await screen.findByRole("link", { name: "Open spool →" });
  response = status(403);
  change("spools", JSON.stringify({ ids: [code] }));
  await screen.findByRole("status", { name: "Spool access required" });
  expect(screen.queryByLabelText("Remaining weight")).toBeNull();
  expect(screen.queryByRole("link")).toBeNull();
});

test("a stream outage marks retained stock stale, and reconnect refreshes it", async () => {
  let response = answer(640);
  const { runtime, open, drop } = fixture(async () => response.clone());
  mount(runtime);
  await waitFor(() => expect(remaining()).toBe("640"));
  response = answer(639);
  open();
  await waitFor(() => expect(remaining()).toBe("639"));
  response = status(502);
  drop();
  await screen.findByRole("alert", { name: "Spool may be out of date" });
  expect(remaining()).toBe("639");
  response = answer(141);
  open();
  await waitFor(() => expect(remaining()).toBe("141"));
  expect(screen.queryByRole("alert")).toBeNull();
  runtime.setSession(null);
  await screen.findByRole("status", { name: "Spool access required" });
  expect(screen.queryByLabelText("Remaining weight")).toBeNull();
});

test("a known spool refreshes when its service publishes a stock notice, not on another spool's notice", async () => {
  let grams = 430;
  const { runtime, change } = fixture(async () => answer(grams));
  mount(runtime);
  await waitFor(() => expect(remaining()).toBe("430"));
  grams = 72;
  change("spools", JSON.stringify({ ids: [other] }));
  change("spools", "malformed");
  change("spools", "[]");
  change("spools", '{"ids":9}');
  await new Promise((resolve) => setImmediate(resolve));
  expect(remaining()).toBe("430");
  change("spools", "{}");
  await waitFor(() => expect(remaining()).toBe("72"));
});

test("a late answer from the previous code cannot replace the current spool", async () => {
  const first = Promise.withResolvers<Response>();
  const { runtime } = fixture((url) => (url.endsWith(other) ? Promise.resolve(answer(167, other)) : first.promise));
  const shown = mount(runtime);
  await screen.findByRole("status", { name: "Loading spool" });
  shown.setAttribute("spool-code", other);
  await waitFor(() => expect(remaining()).toBe("167"));
  first.resolve(answer(800));
  await new Promise((resolve) => setImmediate(resolve));
  expect(remaining()).toBe("167");
});

test("reattaching a spool refreshes the same code with its current weight", async () => {
  let grams = 430;
  const { runtime } = fixture(async () => answer(grams));
  const shown = mount(runtime);
  await waitFor(() => expect(remaining()).toBe("430"));
  shown.remove();
  grams = 72;
  document.body.append(shown);
  await waitFor(() => expect(remaining()).toBe("72"));
});

test.each([
  ["non-object", null],
  ["wrong spool", { code: other }],
  ["missing archive flag", { code }],
  ["no weight", { code, color: null, archived_at: null, remaining_grams: null }],
  ["bad color", { code, color: { name: 42 }, archived_at: null, remaining_grams: 0, starting_grams: 1000 }],
])("a malformed successful answer (%s) is unavailable, not zero grams", async (_description, json) => {
  const { runtime } = fixture(async () => Response.json(json));
  mount(runtime);
  await screen.findByRole("alert", { name: "Spool unavailable" });
  expect(screen.queryByLabelText("Remaining weight")).toBeNull();
});
