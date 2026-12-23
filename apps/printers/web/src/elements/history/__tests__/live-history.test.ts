import { expect, test } from "bun:test";
import { mock } from "node:test";
import { fixture, history, historyReply, SESSION, settle, status, tally } from "./fixture";

test("a successful empty history has no sample rows or summary statistics", async () => {
  const view = fixture(() => historyReply({ points: [], stats: null })).mount();
  await view.waitForState("empty");
  expect(view.screen.getByRole("status")).not.toBeNull();
  expect(view.screen.queryByRole("rowheader")).toBeNull();
  expect(view.screen.queryByRole("definition")).toBeNull();
});

test.each([
  { ...history(), job_started: "yesterday" },
  { ...history(), points: [{ at: 5, value: "60°", target: null }] },
  { ...history(), stats: { now: 80 } },
])("malformed JSON history is shown as a failed read, not drawn", async (body) => {
  const view = fixture(() => Response.json(body)).mount();
  await view.waitForState("failed");
  expect(view.screen.getByRole("alert")).not.toBeNull();
  expect(view.screen.queryByRole("img")).toBeNull();
});

test("a sampled event updates only the named printer's open graphs on the shared stream", async () => {
  let sampled = 60;
  const host = fixture(() => historyReply({ stats: tally(sampled) }));
  const bed = host.mount();
  const fan = host.mount({ series: "fan:Part", name: "Part fan", unit: "%" });
  const other = host.mount({ printerId: "2" });
  await Promise.all([bed.waitForState("ready"), fan.waitForState("ready"), other.waitForState("ready")]);
  const stream = host.stream();
  expect(stream.url).toBe("/api/printers/events");
  sampled = 70;
  stream.notice(["1"]);
  await settle();
  expect(bed.stats()[0]).toBe("70°");
  expect(fan.stats()[0]).toBe("70%");
  expect(other.stats()[0]).toBe("60°");
  bed.panel.remove();
  fan.panel.remove();
  expect(stream.closed).toBe(false);
  other.panel.remove();
  expect(stream.closed).toBe(true);
});

test("stream outages refresh visible history then poll every 60 seconds until recovery", async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  let sampled = 60;
  const host = fixture(() => historyReply({ stats: tally(sampled) }));
  const view = host.mount();
  try {
    await view.waitForState("ready");
    const stream = host.stream();
    stream.dispatchEvent(new Event("open"));
    await settle();
    sampled = 65;
    mock.timers.tick(60_000);
    await settle();
    expect(view.stats()[0]).toBe("60°");

    stream.dispatchEvent(new Event("error"));
    await settle();
    expect(view.stats()[0]).toBe("65°");
    sampled = 70;
    mock.timers.tick(59_999);
    await settle();
    expect(view.stats()[0]).toBe("65°");
    mock.timers.tick(1);
    await settle();
    expect(view.stats()[0]).toBe("70°");

    sampled = 75;
    stream.dispatchEvent(new Event("open"));
    await settle();
    expect(view.stats()[0]).toBe("75°");
    sampled = 80;
    mock.timers.tick(60_000);
    await settle();
    expect(view.stats()[0]).toBe("75°");
  } finally {
    view.panel.remove();
    mock.timers.reset();
  }
});

test("disconnecting aborts an open read and a late reply cannot be shown on reconnection", async () => {
  const start = Promise.withResolvers<RequestInit>();
  const first = Promise.withResolvers<Response>();
  let remounted = false;
  const host = fixture((_url, init) => {
    if (remounted) return historyReply({ stats: tally(80) });
    start.resolve(init);
    return first.promise;
  });
  const view = host.mount();
  const { signal } = await start.promise;
  const stream = host.stream();
  view.panel.remove();
  expect(signal?.aborted).toBe(true);
  expect(stream.closed).toBe(true);
  first.resolve(historyReply({ stats: tally(30) }));
  await settle();
  remounted = true;
  host.doc.body.append(view.panel);
  await view.waitForState("ready");
  expect(view.stats()[0]).toBe("80°");
});

test("a replacement session cannot see a graph read under the previous session", async () => {
  let replaced = false;
  const later = Promise.withResolvers<Response>();
  const host = fixture(() => (replaced ? later.promise : historyReply()));
  const view = host.mount();
  await view.waitForState("ready");
  replaced = true;
  host.runtime.setSession({ ...SESSION, epoch: 2 });
  await view.waitForState("loading");
  expect(view.screen.queryByRole("table")).toBeNull();
  later.resolve(historyReply({ stats: tally(80) }));
  await view.waitForState("ready");
  expect(view.stats()[0]).toBe("80°");
});

test("signing out removes the graph and releases the change stream", async () => {
  const host = fixture();
  const view = host.mount();
  await view.waitForState("ready");
  const stream = host.stream();
  host.runtime.setSession(null);
  await view.waitForState("signed-out");
  expect(view.screen.queryByRole("table")).toBeNull();
  expect(stream.closed).toBe(true);
});

test.each([
  [401, "signed-out"],
  [403, "unavailable"],
  [404, "unavailable"],
] as const)("a refresh refused with %d hides the previous graph", async (code, state) => {
  let refused = false;
  const host = fixture(() => (refused ? status(code) : historyReply()));
  const view = host.mount();
  await view.waitForState("ready");
  refused = true;
  host.stream().notice(["1"]);
  await view.waitForState(state);
  expect(view.screen.queryByRole("table")).toBeNull();
});

test("when Printers is not installed history is distinct from a failed read", async () => {
  const view = fixture(undefined, { installed: [] }).mount();
  await view.waitForState("not-installed");
  expect(view.screen.getByRole("status")).not.toBeNull();
  expect(view.screen.queryByRole("table")).toBeNull();
});
