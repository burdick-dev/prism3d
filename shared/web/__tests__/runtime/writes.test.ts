import { expect, test } from "bun:test";
import type { Mutation } from "../../src/runtime";
import { bob, fixture, inventory, machines, type RecordValue, reader, record, settle } from "./fixture";

interface Edit {
  readonly id: string;
  readonly name: string;
}
type Outcome = { ok: true; data: RecordValue } | { ok: false; notice: string; gone?: boolean };

const edit: Mutation<Edit, Outcome> = {
  owner: inventory,
  record: ({ id }) => ["records", id],
  async write({ id, name }, { request }) {
    const response = await request(`records/${id}`, { method: "PATCH", body: JSON.stringify({ name }) });
    return response.json();
  },
  effects(outcome, { id }, cache) {
    if (outcome.ok) cache.replace(record(id), outcome.data);
    else if (outcome.gone) cache.invalidate(["records", id]);
  },
};

test("writes to the same record send in order across definitions; another record does not wait", async () => {
  const { runtime, http } = fixture();
  const first = runtime.mutate(edit, { id: "red", name: "First" });
  const second = runtime.mutate({ ...edit }, { id: "red", name: "Second" });
  const parallel = runtime.mutate(edit, { id: "blue", name: "Other" });

  const a = await http.at(0);
  const b = await http.at(1);
  expect([a.url, a.init.body, b.url, b.init.body]).toEqual([
    "/api/inventory/records/red",
    '{"name":"First"}',
    "/api/inventory/records/blue",
    '{"name":"Other"}',
  ]);
  const other: Outcome = { ok: true, data: { name: "Other" } };
  b.reply(other);
  expect(await parallel).toEqual(other);
  const refusal: Outcome = { ok: false, notice: "Not applied" };
  a.reply(refusal, 409);
  expect(await first).toEqual(refusal);
  const c = await http.at(2);
  expect([c.url, c.init.body]).toEqual(["/api/inventory/records/red", '{"name":"Second"}']);
  const result: Outcome = { ok: true, data: { name: "Second" } };
  c.reply(result);
  expect(await second).toEqual(result);
});

test("a full write answer replaces the record and refetches it without applying stale in-flight data", async () => {
  const { runtime, http } = fixture();
  const shown = reader(runtime, record("red"));
  const before = await http.at(0);
  const result = runtime.mutate(edit, { id: "red", name: "Saved" });
  (await http.at(1)).reply({ ok: true, data: { name: "Saved" } });
  expect(await result).toEqual({ ok: true, data: { name: "Saved" } });
  await shown.ready("Saved");
  expect(before.init.signal?.aborted).toBe(true);
  before.reply({ name: "Old read" });
  (await http.at(2)).reply({ name: "Current" });
  await shown.ready("Current");
  expect(shown.values).toEqual([
    { status: "loading" },
    { status: "ready", data: { name: "Saved" } },
    { status: "ready", data: { name: "Current" } },
  ]);
});

test("ordinary refusal preserves the answer, but a gone outcome refreshes it without replacing it", async () => {
  const { runtime, http } = fixture();
  const shown = reader(runtime, record("red"));
  (await http.at(0)).reply({ name: "Last known" });
  await shown.ready("Last known");
  const refused = runtime.mutate(edit, { id: "red", name: "Denied" });
  (await http.at(1)).reply({ ok: false, notice: "Refused" }, 403);
  expect(await refused).toEqual({ ok: false, notice: "Refused" });
  expect(http.seen).toHaveLength(2);
  const vanished = runtime.mutate(edit, { id: "red", name: "Gone" });
  (await http.at(2)).reply({ ok: false, gone: true, notice: "Gone" }, 404);
  expect(await vanished).toEqual({ ok: false, gone: true, notice: "Gone" });
  const refresh = await http.at(3);
  expect(shown.values.at(-1)).toEqual({ status: "ready", data: { name: "Last known" } });
  refresh.reply({}, 404);
  expect(await shown.until((value) => value.status === "failed")).toMatchObject({
    status: "failed",
    data: { name: "Last known" },
  });
});

test("partial success only invalidates the app's affected answers", async () => {
  const { runtime, http } = fixture();
  const shown = reader(runtime, record("red"));
  const other = reader(runtime, record("red", machines));
  (await http.at(0)).reply({ name: "Before edit" });
  (await http.at(1)).reply({ name: "Machine" });
  await Promise.all([shown.ready("Before edit"), other.ready("Machine")]);
  const partial: Mutation<Edit, { id: string }> = {
    ...edit,
    write: async ({ id }, { request }) => (await request(`records/${id}`, { method: "PATCH" })).json(),
    effects: ({ id }, _input, cache) => cache.invalidate(["records", id]),
  };
  const result = runtime.mutate(partial, { id: "red", name: "Edited" });
  (await http.at(2)).reply({ id: "red" });
  expect(await result).toEqual({ id: "red" });
  const refresh = await http.at(3);
  expect(shown.values.at(-1)).toEqual({ status: "ready", data: { name: "Before edit" } });
  expect(refresh.url).toBe("/api/inventory/records/red");
  refresh.reply({ name: "Edited" });
  await shown.ready("Edited");
  expect(other.values).toEqual([{ status: "loading" }, { status: "ready", data: { name: "Machine" } }]);
  expect(http.seen).toHaveLength(4);
});

test("session rotation refuses queued writes and discards an already sent write's late outcome", async () => {
  const { runtime, http } = fixture();
  const first = runtime.mutate(edit, { id: "red", name: "Sent" });
  const queued = runtime.mutate(edit, { id: "red", name: "Never sent" });
  const rejected = Promise.allSettled([first, queued]);
  const sent = await http.at(0);
  runtime.setSession(bob);
  expect(await rejected).toEqual([
    { status: "rejected", reason: expect.objectContaining({ code: "session-changed" }) },
    { status: "rejected", reason: expect.objectContaining({ code: "session-changed" }) },
  ]);
  expect(sent.init.signal?.aborted).toBe(true);
  sent.reply({ ok: true, data: { name: "Late old-session write" } });
  const shown = reader(runtime, record("red"));
  (await http.at(1)).reply({ name: "Current profile" });
  await shown.ready("Current profile");
  await settle();
  expect(shown.values).toEqual([{ status: "loading" }, { status: "ready", data: { name: "Current profile" } }]);
  expect(http.seen).toHaveLength(2);
});

test("a caller deadline aborts only its request, not its session", async () => {
  const { runtime, http } = fixture();
  const caller = new AbortController();
  const phases: AbortSignal[] = [];
  const withSignal: Mutation<Edit, Outcome> = {
    ...edit,
    async write({ id }, { request, signal }) {
      phases.push(signal);
      const response = await request(`records/${id}`, { method: "PATCH", signal: caller.signal });
      return response.json();
    },
  };
  const invoked = runtime.mutate(withSignal, { id: "red", name: "Pending" });
  const result = invoked.catch((error: unknown) => error);
  const pending = await http.at(0);
  const cancel = new DOMException("Canceled", "AbortError");
  caller.abort(cancel);
  expect(pending.init.credentials).toBe("same-origin");
  expect(pending.init.signal?.reason).toBe(cancel);
  expect(phases[0]?.aborted).toBe(false);
  pending.fail(cancel);
  expect(await result).toBe(cancel);
  expect(runtime.session?.access.role).toBe("admin");
  await expect(runtime.mutate(withSignal, { id: "red", name: "Already canceled" })).rejects.toBe(cancel);
  expect(http.seen).toHaveLength(1);
});

test("session replacement still rejects both in-flight and queued writes with caller cancellation", async () => {
  const { runtime, http } = fixture();
  const caller = new AbortController();
  const replacing: Mutation<Edit, Outcome> = {
    ...edit,
    async write({ id }, { request }) {
      return (await request(`records/${id}`, { method: "PATCH", signal: caller.signal })).json();
    },
  };
  const sent = runtime.mutate(replacing, { id: "red", name: "Sent" });
  const queued = runtime.mutate(replacing, { id: "red", name: "Never sent" });
  const all = Promise.allSettled([sent, queued]);
  const active = await http.at(0);
  runtime.setSession(bob);
  expect(active.init.signal?.aborted).toBe(true);
  expect(caller.signal.aborted).toBe(false);
  const rejected = {
    status: "rejected",
    reason: expect.objectContaining({ code: "session-changed" }),
  } as const;
  expect(await all).toEqual([rejected, rejected]);
  active.reply({ ok: true, data: { name: "Not shown" } });
  await settle();
  expect(http.seen).toHaveLength(1);
});

test("no mutation dispatches while its owner is missing or the runtime is signed out", async () => {
  const { runtime, http } = fixture({ installed: [{ id: "inventory", apiBase: "/api/inventory" }] });
  await expect(runtime.mutate({ ...edit, owner: machines }, { id: "red", name: "Other" })).rejects.toHaveProperty(
    "code",
    "not-installed",
  );
  runtime.setSession(null);
  await expect(runtime.mutate(edit, { id: "red", name: "New" })).rejects.toHaveProperty("code", "signed-out");
  expect(http.seen).toHaveLength(0);
});

test("a mutation definition cannot replace another owner's cached record", async () => {
  const { runtime, http } = fixture();
  const shown = reader(runtime, record("red", machines));
  (await http.at(0)).reply({ name: "Machine" });
  await shown.ready("Machine");
  const wrongOwner: Mutation<Edit, Outcome> = {
    ...edit,
    effects(outcome, _, cache) {
      if (outcome.ok) cache.replace(record("red", machines), outcome.data);
    },
  };
  const result = runtime.mutate(wrongOwner, { id: "red", name: "Wrong" });
  (await http.at(1)).reply({ ok: true, data: { name: "Wrong" } });
  await expect(result).rejects.toBeInstanceOf(TypeError);
  expect(shown.values.at(-1)).toEqual({ status: "ready", data: { name: "Machine" } });
});
