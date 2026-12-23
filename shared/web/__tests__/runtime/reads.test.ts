import { expect, test } from "bun:test";
import { BrowserRuntime, installRuntime, RuntimeError, runtimeFor } from "../../src/runtime";
import { alice, bob, fixture, machines, ReadFailure, reader, record, settle } from "./fixture";

test("the host installs one runtime per document", () => {
  const first = document.implementation.createHTMLDocument();
  const second = document.implementation.createHTMLDocument();
  expect(() => runtimeFor(first)).toThrow(TypeError);
  const runtime = installRuntime(first, { installed: [] });
  expect(runtimeFor(first)).toBe(runtime);
  expect(() => installRuntime(first, { installed: [] })).toThrow(TypeError);
  expect(installRuntime(second, { installed: [] })).not.toBe(runtime);
});

test("caller cancellation and query teardown both abort a read with a caller signal", async () => {
  const { runtime, http } = fixture();
  const caller = new AbortController();
  const original = record("red");
  const definition = {
    ...original,
    read: async ({ request }: Parameters<typeof original.read>[0]) => {
      const response = await request("records/red", { signal: caller.signal });
      return await response.json();
    },
  };
  const read = reader(runtime, definition);
  const pending = await http.at(0);
  runtime.setSession(bob);
  expect(pending.init.signal?.aborted).toBe(true);
  expect(caller.signal.aborted).toBe(false);
  const current = await http.at(1);
  const canceled = new DOMException("Superseded", "AbortError");
  caller.abort(canceled);
  expect(current.init.signal?.reason).toBe(canceled);
  current.fail(canceled);
  await read.until((answer) => answer.status === "failed");
  pending.reply({ name: "Old account" });
  await settle();
  expect(read.values.some((answer) => answer.status === "ready")).toBe(false);
});

test("places only installed publications and distinguishes missing assembly from an uninstalled app", async () => {
  const item = document.createElement("div");
  const installed = [{ id: "inventory", apiBase: "/api/inventory/" }];
  const runtime = new BrowserRuntime({
    installed,
    placeElement: async (owner, tag) => {
      if (owner !== "inventory" || tag !== "inventory-record") throw new Error("There is no publication");
      return item;
    },
  });
  expect(await runtime.place("inventory", "inventory-record")).toBe(item);
  await expect(runtime.place("inventory", "inventory-missing")).rejects.toBeInstanceOf(Error);
  await expect(runtime.place("printers", "printers-card")).rejects.toBeInstanceOf(RuntimeError);
  await expect(new BrowserRuntime({ installed }).place("inventory", "inventory-record")).rejects.toBeInstanceOf(
    TypeError,
  );
});

test("a missing app starts neither a request nor a stream; an installed outage can retry", async () => {
  const { runtime, http, streams } = fixture({ installed: [{ id: "inventory", apiBase: "/api/inventory" }] });
  expect(runtime.apiBase("machines")).toBeUndefined();
  const missing = reader(runtime, record("north", machines));
  expect(missing.values).toEqual([{ status: "not-installed" }]);
  runtime.setSession(bob);
  expect(missing.values).toEqual([{ status: "not-installed" }]);
  expect(http.seen).toHaveLength(0);
  expect(streams).toHaveLength(0);

  const shown = reader(runtime, record("red"));
  (await http.at(0)).reply({}, 503);
  const failure = await shown.until((value) => value.status === "failed");
  expect(failure).toEqual({ status: "failed", error: expect.any(ReadFailure), data: undefined });
  expect(failure?.status === "failed" && failure.error).toHaveProperty("code", 503);
  shown.retry();
  (await http.at(1)).reply({ name: "Recovered" });
  expect(await shown.ready("Recovered")).toEqual({ status: "ready", data: { name: "Recovered" } });
});

test("the twenty consumers share a read and get one update each when its answer changes", async () => {
  const { runtime, http, streams, streamAt } = fixture();
  const readers = Array.from({ length: 20 }, () => reader(runtime, record("red")));
  const first = await http.at(0);
  expect(http.seen).toHaveLength(1);
  expect(streams).toHaveLength(1);
  first.reply({ name: "Before" });
  await Promise.all(readers.map((shown) => shown.ready("Before")));

  streamAt().emit("open");
  (await http.at(1)).reply({ name: "Before" });
  await settle();
  expect(readers.map(({ values }) => values.length)).toEqual(Array(20).fill(2));

  streamAt().change(["red"]);
  (await http.at(2)).reply({ name: "After" });
  await Promise.all(readers.map((shown) => shown.ready("After")));
  expect(http.seen).toHaveLength(3);
  for (const shown of readers) {
    expect(shown.values).toEqual([
      { status: "loading" },
      { status: "ready", data: { name: "Before" } },
      { status: "ready", data: { name: "After" } },
    ]);
  }
});

test("only opted-in readers see a cached answer refreshing without a data change", async () => {
  const { runtime, http, streamAt } = fixture();
  const answer = record("red");
  const normal = reader(runtime, answer);
  const pagination = reader(runtime, { ...answer, reportRefreshing: true });
  (await http.at(0)).reply({ name: "Before" });
  await pagination.until((value) => value.status === "ready" && value.refreshing === false);
  streamAt().change(["red"]);
  const pending = await http.at(1);
  expect(pagination.values.at(-1)).toEqual({ status: "ready", data: { name: "Before" }, refreshing: true });
  expect(normal.values).toHaveLength(2);
  pending.reply({ name: "Before" });
  await settle();
  expect(pagination.values.at(-1)).toEqual({ status: "ready", data: { name: "Before" }, refreshing: false });
  expect(normal.values).toHaveLength(2);
});

test("caller cancellation and query teardown both abort a read with a caller signal", async () => {
  const { runtime, http } = fixture();
  const caller = new AbortController();
  const original = record("red");
  const definition = {
    ...original,
    read: async ({ request }: Parameters<typeof original.read>[0]) => {
      const response = await request("records/red", { signal: caller.signal });
      return await response.json();
    },
  };
  const read = reader(runtime, definition);
  const pending = await http.at(0);
  runtime.setSession(bob);
  expect(pending.init.signal?.aborted).toBe(true);
  expect(caller.signal.aborted).toBe(false);
  const current = await http.at(1);
  const canceled = new DOMException("Superseded", "AbortError");
  caller.abort(canceled);
  expect(current.init.signal?.reason).toBe(canceled);
  current.fail(canceled);
  await read.until((answer) => answer.status === "failed");
  pending.reply({ name: "Old account" });
  await settle();
  expect(read.values.some((answer) => answer.status === "ready")).toBe(false);
});

test("a targeted notice updates only the named owner records, including a kind-wide notice", async () => {
  const { runtime, http, streamAt } = fixture();
  const red = reader(runtime, record("red"));
  const blue = reader(runtime, record("blue"));
  const other = reader(runtime, record("red", machines));
  (await http.at(0)).reply({ name: "Red" });
  (await http.at(1)).reply({ name: "Blue" });
  (await http.at(2)).reply({ name: "Machine" });
  await Promise.all([red.ready("Red"), blue.ready("Blue"), other.ready("Machine")]);

  streamAt().emit("records");
  streamAt().change([]);
  streamAt().change(["red"]);
  expect((await http.at(3)).url).toBe("/api/inventory/records/red");
  (await http.at(3)).reply({ name: "New red" });
  await red.ready("New red");
  expect(blue.values.at(-1)).toEqual({ status: "ready", data: { name: "Blue" } });
  expect(other.values.at(-1)).toEqual({ status: "ready", data: { name: "Machine" } });
  expect(http.seen).toHaveLength(4);

  streamAt().change();
  (await http.at(4)).reply({ name: "Any red" });
  (await http.at(5)).reply({ name: "Any blue" });
  await Promise.all([red.ready("Any red"), blue.ready("Any blue")]);
  expect(other.values).toHaveLength(2);
});

test("a failed background read keeps the previous answer and later clears its error", async () => {
  const { runtime, http, streamAt } = fixture();
  const shown = reader(runtime, record("red"));
  (await http.at(0)).reply({ name: "Last known" });
  await shown.ready("Last known");
  streamAt().change(["red"]);
  (await http.at(1)).reply({}, 502);
  expect(await shown.until((value) => value.status === "failed")).toEqual({
    status: "failed",
    data: { name: "Last known" },
    error: expect.any(ReadFailure),
  });
  streamAt().change(["red"]);
  (await http.at(2)).reply({ name: "Current" });
  expect(await shown.ready("Current")).toEqual({ status: "ready", data: { name: "Current" } });
});

test("a profile switch discards old cache, pending reads and late events", async () => {
  const { runtime, http, streamAt } = fixture();
  const shown = reader(runtime, record("red"));
  (await http.at(0)).reply({ name: "Alice only" });
  await shown.ready("Alice only");
  streamAt().change(["red"]);
  const old = await http.at(1);

  runtime.setSession(bob);
  expect(runtime.session?.access).toEqual(bob.access);
  expect(old.init.signal?.aborted).toBe(true);
  expect(shown.values.at(-1)).toEqual({ status: "loading" });
  expect(streamAt().closed).toBe(true);
  expect(streamAt(1).closed).toBe(false);
  const current = await http.at(2);
  streamAt().emit("open");
  streamAt().emit("error");
  streamAt().emit("reset");
  streamAt().change(["red"]);
  old.reply({ name: "Late Alice" });
  current.reply({ name: "Bob only" });
  await shown.ready("Bob only");
  expect(shown.values.slice(2)).toEqual([{ status: "loading" }, { status: "ready", data: { name: "Bob only" } }]);
  expect(http.seen).toHaveLength(3);
});

test("an unchanged permission snapshot preserves the cache; an explicit same-profile session change clears it", async () => {
  const { runtime, http, streamAt } = fixture();
  const shown = reader(runtime, record("red"));
  (await http.at(0)).reply({ name: "Old session" });
  await shown.ready("Old session");
  runtime.setSession({ epoch: alice.epoch, access: { ...alice.access } });
  expect(shown.values.at(-1)).toEqual({ status: "ready", data: { name: "Old session" } });
  expect(streamAt().closed).toBe(false);
  runtime.setSession({ ...alice, epoch: 9 });
  expect(shown.values.at(-1)).toEqual({ status: "loading" });
  expect(streamAt().closed).toBe(true);
  (await http.at(1)).reply({ name: "New session" });
  await shown.ready("New session");
  runtime.setSession(null);
  expect(shown.values.at(-1)).toEqual({ status: "signed-out" });
  expect(runtime.session).toBeNull();
});

test("a guest preview never comes from an uninitialized runtime", () => {
  const runtime = new BrowserRuntime({ installed: [{ id: "inventory", apiBase: "/api/inventory/" }] });
  const shown = reader(runtime, record("red"));
  expect(shown.values).toEqual([{ status: "signed-out" }]);
  expect(runtime.session).toBeNull();
});
