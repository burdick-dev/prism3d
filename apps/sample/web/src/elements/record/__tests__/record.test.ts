import { afterEach, expect, test } from "bun:test";
import { BrowserRuntime, type FetchApi } from "@prism3d/shared/runtime";
import { fireEvent, screen } from "@testing-library/dom";
import { element } from "../record";

customElements.define("sample-record", element);

const runtimes = new Set<BrowserRuntime>();
afterEach(() => {
  document.body.replaceChildren();
  for (const runtime of runtimes) runtime.setSession(null);
  runtimes.clear();
});

function setup(fetch: FetchApi, installed = true) {
  const source = Object.assign(new EventTarget(), { close() {} });
  let requests = 0;
  const runtime = new BrowserRuntime({
    installed: installed ? [{ id: "sample", apiBase: "/api/sample/" }] : [],
    openChanges: () => source,
    fetch: (url, init) => {
      requests++;
      return fetch(url, init);
    },
  });
  runtimes.add(runtime);
  runtime.setSession({ epoch: 1, access: { role: "guest" } });
  return {
    runtime,
    requests: () => requests,
    change: (id: string) => source.dispatchEvent(new MessageEvent("record", { data: JSON.stringify({ id }) })),
    notice: (data: string) => source.dispatchEvent(new MessageEvent("record", { data })),
  };
}

function mount(runtime: BrowserRuntime, id = "first") {
  const placed = document.createElement("sample-record");
  if (!(placed instanceof element)) throw new Error("The sample Custom Element is not registered");
  placed.runtime = runtime;
  placed.setAttribute("record-id", id);
  document.body.append(placed);
  return placed;
}

const answer = (name: string) => Response.json({ name });
const status = (code: number) => new Response(null, { status: code });
const settle = () => new Promise<void>((resolve) => setImmediate(resolve));

test("renders the record in light DOM and publishes the selected ID", async () => {
  const { runtime } = setup(async () => answer("First record"));
  const placed = mount(runtime);
  expect(await screen.findByRole("heading", { name: "First record" })).toBe(screen.getByRole("heading"));
  expect(placed.shadowRoot).toBeNull();
  const selection = new Promise((resolve) => {
    document.body.addEventListener(
      "sample-record-selected",
      (event) => resolve(event instanceof CustomEvent ? event.detail : null),
      { once: true },
    );
  });
  fireEvent.click(screen.getByRole("button", { name: "Select sample" }));
  expect(await selection).toEqual({ recordId: "first" });
});

test("shows a labelled loading state before reporting an empty record", async () => {
  const result = Promise.withResolvers<Response>();
  const { runtime } = setup(() => result.promise);
  mount(runtime);
  expect(await screen.findByRole("status", { name: "Loading record" })).toBe(screen.getByLabelText("Loading record"));
  result.resolve(status(404));
  expect(await screen.findByRole("status", { name: "No record" })).toBe(screen.getByLabelText("No record"));
});

test("shows an empty state without a record ID and makes no request", async () => {
  const { runtime, requests } = setup(async () => answer("Unexpected"));
  const placed = mount(runtime, "");
  placed.removeAttribute("record-id");
  expect(await screen.findByRole("status", { name: "No record" })).toBe(screen.getByLabelText("No record"));
  expect(placed.hasAttribute("runtime")).toBe(false);
  expect(requests()).toBe(0);
});

test("distinguishes signed out from a read failure", async () => {
  const { runtime } = setup(async () => status(401));
  mount(runtime);
  expect(await screen.findByRole("status", { name: "Signed out" })).toBe(screen.getByLabelText("Signed out"));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("an element mounted without its installed service reports that state without sending a request", async () => {
  const { runtime, requests } = setup(async () => answer("Unexpected"), false);
  mount(runtime);
  expect(await screen.findByRole("status", { name: "Not installed" })).toBe(screen.getByLabelText("Not installed"));
  expect(requests()).toBe(0);
});

test("recovers from an unavailable API when the reader retries", async () => {
  let current = status(503);
  const { runtime } = setup(async () => current);
  mount(runtime);
  await screen.findByRole("alert");
  current = answer("Recovered record");
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await screen.findByRole("heading", { name: "Recovered record" });
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a response without record data shows an error rather than an empty success", async () => {
  const { runtime } = setup(async () => Response.json({ name: 12 }));
  mount(runtime);
  expect(await screen.findByRole("alert")).toBe(screen.getByRole("alert"));
  expect(screen.queryByRole("heading")).toBeNull();
});

test("a late answer cannot replace a new record", async () => {
  const first = Promise.withResolvers<Response>();
  const { runtime } = setup((url) =>
    url === "/api/sample/records/first" ? first.promise : Promise.resolve(answer("Second record")),
  );
  const placed = mount(runtime);
  await screen.findByRole("status", { name: "Loading record" });
  placed.setAttribute("record-id", "second");
  const heading = await screen.findByRole("heading", { name: "Second record" });
  first.resolve(answer("Stale record"));
  await settle();
  expect(screen.getByRole("heading", { name: "Second record" })).toBe(heading);
});

test("reconnecting refreshes the record even without new inputs", async () => {
  let name = "Before disconnect";
  const { runtime } = setup(async () => answer(name));
  const placed = mount(runtime);
  await screen.findByRole("heading", { name });
  placed.remove();
  name = "After reconnect";
  document.body.append(placed);
  expect(await screen.findByRole("heading", { name })).toBe(screen.getByRole("heading"));
});

test("twenty elements share one request and receive one update each when the record changes", async () => {
  let name = "First version";
  const { runtime, requests, change, notice } = setup(async (url) =>
    answer(url === "/api/sample/records/first" ? name : "Unrelated"),
  );
  const placements = Array.from({ length: 20 }, () => mount(runtime));
  mount(runtime, "other");
  expect(await screen.findAllByRole("heading", { name })).toHaveLength(20);
  expect(await screen.findAllByRole("heading", { name: "Unrelated" })).toHaveLength(1);
  expect(requests()).toBe(2);
  const updates = placements.map((placed) => {
    const counts = { changes: 0 };
    new MutationObserver((records) => {
      counts.changes += records.length;
    }).observe(placed, { characterData: true, childList: true, subtree: true });
    return counts;
  });
  const otherHeading = screen.getByRole("heading", { name: "Unrelated" });
  notice("malformed");
  notice('{"id":3}');
  await settle();
  expect(requests()).toBe(2);
  name = "Next version";
  change("first");
  expect(await screen.findAllByRole("heading", { name })).toHaveLength(20);
  expect(updates.map(({ changes }) => changes)).toEqual(Array(20).fill(1));
  expect(screen.getByRole("heading", { name: "Unrelated" })).toBe(otherHeading);
  expect(requests()).toBe(3);
});

test("a background outage leaves the visible answer with a warning until access is lost", async () => {
  let current = answer("Kept version");
  const { runtime, change } = setup(async () => current.clone());
  mount(runtime);
  await screen.findByRole("heading", { name: "Kept version" });
  current = status(503);
  change("first");
  expect(await screen.findByRole("alert")).toBe(screen.getByRole("alert"));
  expect(screen.getByRole("heading", { name: "Kept version" }).isConnected).toBe(true);
  runtime.setSession(null);
  expect(await screen.findByRole("status", { name: "Signed out" })).toBe(screen.getByLabelText("Signed out"));
  expect(screen.queryByRole("heading")).toBeNull();
});
