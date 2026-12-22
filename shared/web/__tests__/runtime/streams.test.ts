import { expect, test } from "bun:test";
import { focusManager } from "@tanstack/query-core";
import { fixture, machines, reader, record, required, settle } from "./fixture";

test("first open, rapid notices, reset and reconnect replace pending reads with no cached answer", async () => {
  const { runtime, http, streams, streamAt } = fixture();
  const shown = reader(runtime, record("red"));
  const first = await http.at(0);
  streamAt().emit("open");
  expect(first.init.signal?.aborted).toBe(true);

  const beforeChange = await http.at(1);
  streamAt().change(["red"]);
  const beforeReset = await http.at(2);
  streamAt().emit("reset");
  const beforeDrop = await http.at(3);
  streamAt().emit("error");
  streamAt().emit("open");
  const recovered = await http.at(4);

  for (const stale of [beforeChange, beforeReset, beforeDrop]) {
    expect(stale.init.signal?.aborted).toBe(true);
    stale.reply({ name: "Obsolete" });
  }
  first.reply({ name: "Old first answer" });
  recovered.reply({ name: "After reconnect" });
  await shown.ready("After reconnect");
  expect(shown.values).toEqual([{ status: "loading" }, { status: "ready", data: { name: "After reconnect" } }]);
  expect(streams).toHaveLength(1);
});

test("a drop, reset and open leave another owner's pending read and fresh cache alone", async () => {
  const { runtime, http, streamAt } = fixture();
  const red = reader(runtime, record("red"));
  const north = reader(runtime, record("north", machines));
  (await http.at(0)).reply({ name: "Red" });
  await red.ready("Red");
  streamAt(1).emit("open");
  const machineRead = await http.at(2);
  streamAt().emit("error");
  streamAt().emit("reset");
  streamAt().emit("open");
  const newRed = await http.at(4);
  expect(machineRead.init.signal?.aborted).toBe(false);
  machineRead.reply({ name: "Machine" });
  newRed.reply({ name: "New red" });
  await Promise.all([north.ready("Machine"), red.ready("New red")]);

  streamAt().emit("error");
  const duringDrop = await http.at(5);
  expect(duringDrop.url).toBe("/api/inventory/records/red");
  const extra = reader(runtime, record("north", machines));
  expect(extra.values).toEqual([{ status: "ready", data: { name: "Machine" } }]);
  duringDrop.reply({ name: "Red at drop" });
  await red.ready("Red at drop");
});

test("one stream stays open for its last reader and shuts down when nobody uses it", async () => {
  const { runtime, http, streams, streamAt } = fixture({ ingressPath: "/api/hassio_ingress/test-prefix/" });
  const red = reader(runtime, record("red"));
  const blue = reader(runtime, record("blue"));
  const first = await http.at(0);
  expect(first.url).toBe("/api/hassio_ingress/test-prefix/api/inventory/records/red");
  expect(first.init.credentials).toBe("same-origin");
  expect(streams.map((stream) => stream.url)).toEqual(["/api/hassio_ingress/test-prefix/api/inventory/events"]);
  first.reply({ name: "First red" });
  await red.ready("First red");
  red.unsubscribe();
  red.unsubscribe();
  expect(streamAt().closed).toBe(false);
  blue.unsubscribe();
  expect(streamAt().closed).toBe(true);
  streamAt().emit("open");
  await settle();
  expect(http.seen).toHaveLength(2);

  const revisited = reader(runtime, record("red"));
  expect(revisited.values).toEqual([{ status: "ready", data: { name: "First red" } }]);
  (await http.at(2)).reply({ name: "Revisited red" });
  expect(streamAt(1).closed).toBe(false);
  await revisited.ready("Revisited red");
});

test("focus revalidates the disconnected owner even with a long freshness policy", async () => {
  const { runtime, http, streamAt } = fixture();
  const red = reader(runtime, { ...record("red"), staleTime: Infinity });
  const other = reader(runtime, { ...record("north", machines), staleTime: Infinity });
  (await http.at(0)).reply({ name: "First red" });
  (await http.at(1)).reply({ name: "First machine" });
  await Promise.all([red.ready("First red"), other.ready("First machine")]);
  streamAt().emit("open");
  streamAt(1).emit("open");
  (await http.at(2)).reply({ name: "Connected red" });
  (await http.at(3)).reply({ name: "Connected machine" });
  await Promise.all([red.ready("Connected red"), other.ready("Connected machine")]);
  try {
    streamAt().emit("error");
    focusManager.setFocused(false);
    focusManager.setFocused(true);
    (await http.at(4)).reply({ name: "Read at focus" });
    expect(await red.ready("Read at focus")).toEqual({ status: "ready", data: { name: "Read at focus" } });
    expect(http.seen).toHaveLength(5);
  } finally {
    focusManager.setFocused(undefined);
  }
});

test("a resource with no change stream keeps a fresh answer across placements", async () => {
  const { runtime, http, streams } = fixture();
  const standalone = record("red", { id: "inventory" });
  const shown = reader(runtime, standalone);
  (await http.at(0)).reply({ name: "Known" });
  await shown.ready("Known");
  shown.unsubscribe();
  const revisited = reader(runtime, standalone);
  expect(revisited.values).toEqual([{ status: "ready", data: { name: "Known" } }]);
  expect(http.seen).toHaveLength(1);
  expect(streams).toHaveLength(0);
});

test("a terminal EventSource error schedules a replacement only for its live owner", async () => {
  const pending = new Set<() => void>();
  const { runtime, http, streams, streamAt } = fixture({
    retryStream: (reconnect) => {
      pending.add(reconnect);
      return () => {
        pending.delete(reconnect);
      };
    },
  });
  const shown = reader(runtime, record("red"));
  (await http.at(0)).reply({ name: "Last known" });
  await shown.ready("Last known");
  const terminalFailure = (index: number) => {
    const source = streamAt(index);
    source.readyState = 2;
    source.emit("error");
  };
  terminalFailure(0);
  terminalFailure(0);
  expect(pending.size).toBe(1);
  const reconnect = required([...pending][0]);
  pending.delete(reconnect);
  reconnect();
  expect(streams.map(({ url }) => url)).toEqual(["/api/inventory/events", "/api/inventory/events"]);
  streamAt().emit("open");
  streamAt(1).emit("open");
  (await http.at(1)).reply({ name: "Recovered" });
  await shown.ready("Recovered");
  expect(http.seen).toHaveLength(2);
  terminalFailure(1);
  expect(pending.size).toBe(1);
  shown.unsubscribe();
  expect(pending.size).toBe(0);
});
