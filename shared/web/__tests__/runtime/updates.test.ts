import { expect, test } from "bun:test";
import type { ReadValue, Resource } from "../../src/runtime";
import { fixture, inventory, machines, reader, record, required, settle, type TestSource } from "./fixture";

type Stock = Record<string, string>;

const stock: Resource<Stock> = {
  owner: inventory,
  key: ["stock"],
  async read({ request }) {
    return (await request("")).json();
  },
  updates: {
    changed: ({ data }) => {
      if (typeof data !== "string") return undefined;
      const [key, value] = data.split(":");
      if (!key || !value) return undefined;
      return { key, apply: (answer) => ({ ...answer, [key]: value }) };
    },
    removed: ({ data }) => {
      if (typeof data !== "string" || !data) return undefined;
      return {
        key: data,
        apply: (answer) => Object.fromEntries(Object.entries(answer).filter(([key]) => key !== data)),
      };
    },
  },
};

function notice(source: TestSource, data: unknown, event = "changed") {
  source.dispatchEvent(new MessageEvent(event, { data }));
}

const ready = (data: Stock): ReadValue<Stock> => ({ status: "ready", data });

test("opt-in polling only runs while the observed owner's stream is disconnected", async () => {
  const polls = new Map<number, () => void>();
  let nextTimer = 0;
  const schedule = required(Object.getOwnPropertyDescriptor(globalThis, "setInterval"));
  const cancel = required(Object.getOwnPropertyDescriptor(globalThis, "clearInterval"));
  Object.defineProperty(globalThis, "setInterval", {
    ...schedule,
    value(run: () => void, delay: number) {
      expect(delay).toBe(2_000);
      const id = ++nextTimer;
      polls.set(id, run);
      return id;
    },
  });
  Object.defineProperty(globalThis, "clearInterval", {
    ...cancel,
    value(id: number) {
      polls.delete(id);
    },
  });
  const { runtime, http, streamAt } = fixture();
  const shown = reader(runtime, { ...stock, pollWhileDisconnected: 2_000 });
  try {
    (await http.at(0)).reply({ red: "Idle" });
    await shown.until((value) => value.status === "ready");
    expect(polls.size).toBe(1);
    streamAt().emit("open");
    (await http.at(1)).reply({ red: "Idle" });
    await settle();
    expect(polls.size).toBe(0);

    streamAt().emit("error");
    (await http.at(2)).reply({ red: "Idle" });
    await settle();
    expect(polls.size).toBe(1);
    required([...polls.values()][0])();
    (await http.at(3)).reply({ red: "Printing" });
    await shown.until((value) => value.status === "ready" && value.data["red"] === "Printing");
    expect(streamAt().closed).toBe(false);

    shown.unsubscribe();
    expect(polls.size).toBe(0);
    expect(streamAt().closed).toBe(true);

    const reopened = reader(runtime, { ...stock, pollWhileDisconnected: 2_000 });
    const replacement = streamAt(1);
    expect(polls.size).toBe(1);
    runtime.setSession(null);
    expect(reopened.values.at(-1)).toEqual({ status: "signed-out" });
    expect(replacement.closed).toBe(true);
    expect(polls.size).toBe(0);
  } finally {
    runtime.setSession(null);
    Object.defineProperty(globalThis, "setInterval", schedule);
    Object.defineProperty(globalThis, "clearInterval", cancel);
  }
});

test("two placements share one owner stream and apply each valid patch once without reading again", async () => {
  const { runtime, http, streamAt, streams } = fixture();
  const decode = required(stock.updates?.["changed"]);
  let admitted = 0;
  const watched: Resource<Stock> = {
    ...stock,
    updates: {
      changed: (event) => {
        const patch = decode(event);
        if (patch) admitted++;
        return patch;
      },
    },
  };
  const first = reader(runtime, watched);
  const second = reader(runtime, watched);
  expect(streams.map(({ url }) => url)).toEqual(["/api/inventory/events"]);
  const initial = await http.at(0);
  expect(initial.url).toBe("/api/inventory/");
  initial.reply({ red: "Idle" });
  await second.until((value) => value.status === "ready");

  notice(streamAt(), {});
  streamAt().emit("changed");
  expect(first.values.at(-1)).toEqual(ready({ red: "Idle" }));
  notice(streamAt(), "red:Printing");
  expect(first.values.at(-1)).toEqual(ready({ red: "Printing" }));
  expect(second.values.at(-1)).toEqual(ready({ red: "Printing" }));
  expect(admitted).toBe(1);

  first.unsubscribe();
  notice(streamAt(), "blue:Idle");
  expect(second.values.at(-1)).toEqual(ready({ red: "Printing", blue: "Idle" }));
  expect(http.seen).toHaveLength(1);
});

test("patches replay on the first stock read without publishing a partial list or aborting the read", async () => {
  const { runtime, http, streamAt } = fixture();
  const shown = reader(runtime, stock);
  streamAt().emit("open");
  const reading = await http.at(1);
  notice(streamAt(), "red:Warming");
  notice(streamAt(), "red:Printing");
  notice(streamAt(), "gone:Replaced");
  notice(streamAt(), "gone", "removed");
  notice(streamAt(), "blue", "removed");
  notice(streamAt(), "blue:Idle");
  expect(reading.init.signal?.aborted).toBe(false);
  expect(shown.values).toEqual([{ status: "loading" }]);

  reading.reply({ red: "Idle", gone: "Old", blue: "Old" });
  await shown.until((value) => value.status === "ready");
  expect(shown.values.at(-1)).toEqual(ready({ red: "Printing", blue: "Idle" }));
  expect(http.seen).toHaveLength(2);
});

test("a stale background read does not overwrite patches already visible in the last answer", async () => {
  const { runtime, http, streamAt } = fixture();
  const shown = reader(runtime, stock);
  (await http.at(0)).reply({ red: "Idle", blue: "Idle" });
  await shown.until((value) => value.status === "ready");
  shown.retry();
  const reading = await http.at(1);
  notice(streamAt(), "red:Printing");
  notice(streamAt(), "blue", "removed");
  expect(shown.values.at(-1)).toEqual(ready({ red: "Printing" }));
  reading.reply({ red: "Idle", blue: "Idle", green: "Idle" });
  await settle();
  expect(shown.values.at(-1)).toEqual(ready({ red: "Printing", green: "Idle" }));
  expect(reading.init.signal?.aborted).toBe(false);
  expect(http.seen).toHaveLength(2);
});

test("after a failed read a patch requests one complete answer and does not hide the failure", async () => {
  const { runtime, http, streamAt } = fixture();
  const shown = reader(runtime, stock);
  (await http.at(0)).reply({ red: "Idle" });
  await shown.until((value) => value.status === "ready");
  shown.retry();
  const failure = new Error("Lost answer");
  const failed = await http.at(1);
  notice(streamAt(), "red:Warming");
  failed.fail(failure);
  await shown.until((value) => value.status === "failed");

  notice(streamAt(), "red:Printing");
  const reading = await http.at(2);
  notice(streamAt(), "red:Cooling");
  expect(shown.values.at(-1)).toEqual({ status: "failed", error: failure, data: { red: "Warming" } });
  reading.reply({ red: "Printing", blue: "Idle" });
  await shown.until((value) => value.status === "ready" && value.data["red"] === "Cooling");
  expect(shown.values.at(-1)).toEqual(ready({ red: "Cooling", blue: "Idle" }));
  expect(http.seen).toHaveLength(3);
});

test("frequent patches to one record coalesce; overflow of distinct keys refreshes before showing an answer", async () => {
  const { runtime, http, streamAt } = fixture();
  const shown = reader(runtime, stock);
  const reading = await http.at(0);
  for (let step = 0; step <= 256; step++) notice(streamAt(), `red:${step}`);
  reading.reply({});
  await shown.until((value) => value.status === "ready");
  expect(shown.values.at(-1)).toEqual(ready({ red: "256" }));

  shown.retry();
  const crowded = await http.at(1);
  for (let id = 0; id <= 256; id++) notice(streamAt(), `item-${id}:New`);
  expect(crowded.init.signal?.aborted).toBe(false);
  expect(http.seen).toHaveLength(2);
  const latest = shown.values.at(-1);
  expect(latest?.status === "ready" && latest.data["item-256"]).toBe("New");
  crowded.reply({ red: "Old" });
  const recovery = await http.at(2);
  expect(shown.values.at(-1)).toBe(latest);
  recovery.reply({ red: "Current", "item-256": "New" });
  await shown.until((value) => value.status === "ready" && value.data["red"] === "Current");
  expect(shown.values.at(-1)).toEqual(ready({ red: "Current", "item-256": "New" }));
});

test("terminal reconnect restores patches to the same query and never accepts notices from the replaced source", async () => {
  let reconnect: (() => void) | undefined;
  const { runtime, http, streamAt } = fixture({
    retryStream: (callback) => {
      reconnect = callback;
      return () => {
        reconnect = undefined;
      };
    },
  });
  const shown = reader(runtime, stock);
  const unrelated = reader(runtime, record("north", machines));
  const old = streamAt();
  old.emit("open");
  (await http.at(2)).reply({ red: "Idle" });
  await shown.until((value) => value.status === "ready");

  old.readyState = 2;
  old.emit("error");
  const duringDrop = await http.at(3);
  required(reconnect)();
  streamAt(2).emit("open");
  const reading = await http.at(4);
  expect(duringDrop.init.signal?.aborted).toBe(true);
  notice(streamAt(2), "red:Printing");
  notice(old, "red:Obsolete");
  expect(shown.values.at(-1)).toEqual(ready({ red: "Printing" }));

  const otherRead = await http.at(1);
  expect(otherRead.init.signal?.aborted).toBe(false);
  otherRead.reply({ name: "North" });
  reading.reply({ red: "Idle", blue: "Idle" });
  await unrelated.ready("North");
  await settle();
  expect(shown.values.at(-1)).toEqual(ready({ red: "Printing", blue: "Idle" }));
  expect(http.seen).toHaveLength(5);
});

test("an unobserved live answer revalidates on return even if another query kept its stream open", async () => {
  const { runtime, http, streamAt, streams } = fixture();
  const other = reader(runtime, record("other"));
  streamAt().emit("open");
  (await http.at(1)).reply({ name: "Other" });
  await other.ready("Other");
  const shown = reader(runtime, stock);
  (await http.at(2)).reply({ red: "Idle" });
  await shown.until((value) => value.status === "ready");
  shown.unsubscribe();
  notice(streamAt(), "red:Printing");
  expect(http.seen).toHaveLength(3);

  const returned = reader(runtime, stock);
  (await http.at(3)).reply({ red: "Printing" });
  await returned.until((value) => value.status === "ready" && value.data["red"] === "Printing");
  expect(streams).toHaveLength(1);
});
