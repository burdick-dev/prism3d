import { expect, test } from "bun:test";
import { BrowserRuntime, type FetchApi } from "@prism3d/shared/runtime";
import { type SnapshotView, showSnapshots } from "../snapshots";

function fixture(fetch: FetchApi, personal = false) {
  const runtime = new BrowserRuntime({ installed: [{ id: "printers", apiBase: "/api/printers/" }], fetch });
  runtime.setSession({ epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } });
  const clock = new Map<number, () => void>();
  let change = Promise.withResolvers<SnapshotView>();
  const stop = showSnapshots(
    { runtime, path: "atlas/camera", revision: "1", interval: 5, personal },
    (view) => {
      change.resolve(view);
      change = Promise.withResolvers<SnapshotView>();
    },
    (task, milliseconds) => {
      clock.set(milliseconds, task);
      return () => clock.delete(milliseconds);
    },
  );
  return {
    next: () => change.promise,
    refresh() {
      const answer = change.promise;
      clock.get(5000)?.();
      return answer;
    },
    stop() {
      stop();
      runtime.setSession(null);
    },
    deadlines: () => [...clock.keys()],
  };
}

function jpeg() {
  return new Response(new Blob(["jpeg"], { type: "image/jpeg" }));
}

test("an allocated snapshot replaces the previous frame at the chosen interval and clears both timers", async () => {
  const view = fixture(async () => jpeg());
  try {
    const original = await view.next();
    const refreshed = await view.refresh();
    expect(original.state).toBe("picture");
    expect(refreshed.state).toBe("picture");
    if (original.state !== "picture" || refreshed.state !== "picture") throw new Error("Expected both pictures");
    expect(refreshed.url).not.toBe(original.url);
  } finally {
    view.stop();
  }
  expect(view.deadlines()).toEqual([]);
});

test("scheduled stills discard the previous picture after a certificate failure and recover on refresh", async () => {
  let certificate = false;
  const view = fixture(async () => (certificate ? Response.json({ error: "certificate" }, { status: 502 }) : jpeg()));
  try {
    expect((await view.next()).state).toBe("picture");
    certificate = true;
    expect(await view.refresh()).toEqual({ state: "certificate" });
    certificate = false;
    expect((await view.refresh()).state).toBe("picture");
  } finally {
    view.stop();
  }
});

test("a failed private Buddy3D snapshot refresh discards its old frame", async () => {
  let available = true;
  const view = fixture(async () => (available ? jpeg() : new Response(null, { status: 404 })), true);
  try {
    expect((await view.next()).state).toBe("picture");
    available = false;
    expect(await view.refresh()).toEqual({ state: "unavailable" });
  } finally {
    view.stop();
  }
});
