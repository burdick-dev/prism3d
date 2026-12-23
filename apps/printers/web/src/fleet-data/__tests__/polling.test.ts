import { expect, test } from "bun:test";
import { printer } from "./fixtures";
import { fleetRuntime, settle } from "./runtime-fixture";

function captureIntervals() {
  let timer = 0;
  const intervals = new Map<number, { readonly delay: number; readonly tick: () => void }>();
  const start = Object.getOwnPropertyDescriptor(globalThis, "setInterval");
  const stop = Object.getOwnPropertyDescriptor(globalThis, "clearInterval");
  if (!start || !stop) throw new Error("Expected interval functions");
  Object.defineProperty(globalThis, "setInterval", {
    ...start,
    value(tick: () => void, delay: number) {
      const id = ++timer;
      intervals.set(id, { delay, tick });
      return id;
    },
  });
  Object.defineProperty(globalThis, "clearInterval", {
    ...stop,
    value(id: number) {
      intervals.delete(id);
    },
  });
  return {
    active: () => [...intervals.values()],
    restore() {
      Object.defineProperty(globalThis, "setInterval", start);
      Object.defineProperty(globalThis, "clearInterval", stop);
    },
  };
}

test("fleet polling stops while the stream is open, and refreshes again at two seconds after a drop", async () => {
  const clock = captureIntervals();
  const { events, http, list } = fleetRuntime();
  const idle = printer({ id: "00000000-0000-4000-8000-000000000001", name: "Atlas" });
  try {
    (await http.next()).respond([idle]);
    await list.when((answer) => answer.status === "ready");
    expect(clock.active().map(({ delay }) => delay)).toEqual([2_000]);

    events.connection("open");
    (await http.next()).respond([idle]);
    await settle();
    expect(clock.active()).toEqual([]);

    events.connection("error");
    (await http.next()).respond([idle]);
    await settle();
    const [poll] = clock.active();
    if (!poll) throw new Error("Expected the fleet to restore its polling after a dropped stream");
    expect(poll.delay).toBe(2_000);
    poll.tick();
    const printing = { ...idle, job_state: "printing" };
    (await http.next()).respond([printing]);
    const answer = await list.when((value) => value.status === "ready" && value.data[0]?.job_state === "printing");
    expect(answer).toEqual({ status: "ready", data: [printing] });
    list.unsubscribe();
    expect(clock.active()).toEqual([]);
  } finally {
    list.unsubscribe();
    clock.restore();
  }
});
