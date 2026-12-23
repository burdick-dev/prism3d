import { expect, test } from "bun:test";
import type { ReadValue, Resource } from "@prism3d/shared/runtime";
import { noDetails } from "../details";
import { filamentRows } from "../filament";
import type { Printer, PrinterModel } from "../printers";
import { toolheadReadings } from "../readings";
import { FleetReadError, modelsResource, printersOwner, printersResource } from "../resources";
import { printer, u1Model } from "./fixtures";
import { fleetRuntime, fleetUrl, observe, settle } from "./runtime-fixture";

const atlas = printer({ id: "00000000-0000-4000-8000-000000000001", name: "Atlas" });
const bench = printer({ id: "00000000-0000-4000-8000-000000000002", name: "Bench" });
const ready = (data: Printer[]): ReadValue<Printer[]> => ({ status: "ready", data });

function expectFailure(answer: ReadValue<Printer[]>, status: number, retained?: Printer[]) {
  if (answer.status !== "failed" || !(answer.error instanceof FleetReadError)) {
    throw new Error("Expected the fleet API's failure");
  }
  expect(answer.error.status).toBe(status);
  expect(answer.data).toEqual(retained);
}

async function connected() {
  const fixture = fleetRuntime();
  (await fixture.http.next()).respond([atlas]);
  await fixture.list.when((answer) => answer.status === "ready");
  fixture.events.connection("open");
  (await fixture.http.next()).respond([atlas]);
  await settle();
  return fixture;
}

test("fleet subscribers share one stream and see printer upserts and removals without another list read", async () => {
  const { runtime, eventPaths, events, list, http } = await connected();
  const secondPlacement = observe(runtime, printersResource);
  expect(eventPaths).toEqual(["/api/printers/events"]);
  expect(secondPlacement.latest()).toEqual(ready([atlas]));
  const readCount = http.calls.length;

  const changed = { ...atlas, bed_temp: 61.2 };
  events.notice("printer", changed);
  events.notice("printer", bench);
  expect(list.latest()).toEqual(ready([changed, bench]));
  expect(secondPlacement.latest()).toEqual(ready([changed, bench]));
  events.notice("removed", { id: atlas.id });
  expect(list.latest()).toEqual(ready([bench]));
  expect(http.calls).toHaveLength(readCount);
  expect(events.closed).toBe(false);
  list.unsubscribe();
  expect(events.closed).toBe(false);
  secondPlacement.unsubscribe();
  expect(events.closed).toBe(true);
});

test("reset replaces the fleet baseline from the existing list endpoint", async () => {
  const { events, list, http } = await connected();
  events.connection("reset");
  const reading = await http.next();
  expect(reading.url).toBe(fleetUrl);
  reading.respond([bench]);
  await list.when((answer) => answer.status === "ready" && answer.data[0]?.id === bench.id);
  expect(list.latest()).toEqual(ready([bench]));
});

test("a printer removed during a read stays removed, and steady printer updates do not stop the read", async () => {
  const { events, list, http } = await connected();
  events.connection("reset");
  const snapshot = await http.next();
  events.notice("removed", { id: atlas.id });
  for (const bed_temp of [18, 31, 48]) events.notice("printer", { ...bench, bed_temp });
  expect(list.latest()).toEqual(ready([{ ...bench, bed_temp: 48 }]));
  expect(snapshot.signal?.aborted).toBe(false);

  const north = printer({ id: "00000000-0000-4000-8000-000000000003", name: "North" });
  snapshot.respond([atlas, bench, north]);
  await list.when((answer) => answer.status === "ready" && answer.data.some(({ id }) => id === north.id));
  expect(list.latest()).toEqual(ready([{ ...bench, bed_temp: 48 }, north]));
});

test("a failed background read preserves removals, and a new event cannot hide the failure before recovery", async () => {
  const { events, list, http } = await connected();
  events.connection("reset");
  const snapshot = await http.next();
  events.notice("removed", { id: atlas.id });
  snapshot.respond(null, 500);
  const failed = await list.when((answer) => answer.status === "failed");
  expectFailure(failed, 500, []);

  events.notice("printer", bench);
  expect(list.latest()).toBe(failed);
  (await http.next()).respond([atlas, bench]);
  await list.when((answer) => answer.status === "ready" && answer.data.length === 2);
  expect(list.latest()).toEqual(ready([atlas, bench]));
});

test("stream opening supersedes the first pending read, and a later notice recovers an initial failure", async () => {
  const { events, list, http } = fleetRuntime();
  const beforeOpen = await http.next();
  events.connection("open");
  const afterOpen = await http.next();
  expect(beforeOpen.signal?.aborted).toBe(true);
  afterOpen.respond(null, 503);
  expectFailure(await list.when((answer) => answer.status === "failed"), 503);

  events.notice("printer", bench);
  const recovery = await http.next();
  events.notice("removed", { id: atlas.id });
  // There is no cached list yet. A retry may show loading, but must not publish a partial fleet.
  expect(list.latest()).toEqual({ status: "loading" });
  recovery.respond([atlas, bench]);
  await list.when((answer) => answer.status === "ready");
  beforeOpen.respond([atlas]);
  await settle();
  expect(list.latest()).toEqual(ready([bench]));
});

test("invalid and incomplete SSE answers cannot replace a real printer or remove it", async () => {
  const { events, list, http } = await connected();
  const count = http.calls.length;
  events.dispatchEvent(new MessageEvent("printer", { data: "[" }));
  events.notice("printer", { ...atlas, bed_temp: "65°" });
  events.notice("printer", { ...atlas, details: {} });
  events.notice("printer", { id: atlas.id, name: "Partial update" });
  events.notice("removed", { id: [atlas.id] });
  expect(list.latest()).toEqual(ready([atlas]));
  expect(http.calls).toHaveLength(count);
});

// Probe the shared owner's history key contract without importing another element's implementation.
function graph(id: string): Resource<number> {
  return {
    owner: printersOwner,
    key: ["history", id, "bed", "print"],
    async read({ request }) {
      const answer: unknown = await (await request(`${id}/history?series=bed&range=print`)).json();
      if (typeof answer !== "number") throw new Error("Expected a sample in the test transport");
      return answer;
    },
  };
}

test("sampled notices refresh only the active history keys belonging to the named printer", async () => {
  const { events, list, http, runtime } = await connected();
  const atlasGraph = observe(runtime, graph(atlas.id));
  const benchGraph = observe(runtime, graph(bench.id));
  const first = `/api/printers/${atlas.id}/history?series=bed&range=print`;
  const second = `/api/printers/${bench.id}/history?series=bed&range=print`;
  (await http.next(first)).respond(58);
  (await http.next(second)).respond(27);
  await atlasGraph.when((answer) => answer.status === "ready");
  await benchGraph.when((answer) => answer.status === "ready");
  atlasGraph.unsubscribe();

  const before = http.calls.length;
  events.notice("sampled", { ids: [atlas.id, bench.id, 21] });
  (await http.next(second)).respond(28);
  await benchGraph.when((answer) => answer.status === "ready" && answer.data === 28);
  expect(http.calls.slice(before).map(({ url }) => url)).toEqual([second]);
  expect(list.latest()).toEqual(ready([atlas]));
});

test("a serialized monitored printer preserves null readings, omitted admin fields, and camera orientation", async () => {
  const { http, list } = fleetRuntime();
  const monitored = {
    ...printer({ status: null, job_state: null, job_name: null, job_progress: null, address: "" }),
    id: "33333333-3333-4333-8333-333333333333",
    location: null,
    serial: null,
    details: { ...noDetails, air_duct: null, motion: null, preparing: null, preparing_step: null },
    errors: [],
    settable: [],
    camera: {
      kind: "mjpeg",
      shown: "",
      revision: "11111111-1111-4111-8111-111111111111",
      orientation: {
        rotation: 90,
        flip_horizontal: false,
        flip_vertical: true,
        aspect_ratio: null,
        revision: "observed",
      },
    },
    plate_cleared: false,
    job_ended_at: null,
    offline_since: null,
    offline_for: null,
    resumed_at: null,
    paused_for: null,
    paused_at: null,
    job_started_at: null,
    door_opened_at: null,
    plate_image: null,
    finish_photo: null,
  } satisfies Printer & { finish_photo: null };
  (await http.next()).respond([monitored]);
  await list.when((answer) => answer.status === "ready");
  expect(list.latest()).toEqual(ready([monitored]));
});

test("a serialized filament unit and toolhead retain their readings, including nullable catalog values", async () => {
  const { http, list } = fleetRuntime();
  const reported = printer({
    id: atlas.id,
    nozzle_temp: 218,
    toolheads: [
      { label: "T1", temperature: 218, target: 220, active: true },
      { label: "T2", temperature: null, target: null, active: false },
    ],
    details: {
      ...noDetails,
      units: [{ id: 0, name: "AMS 1", humidity: 18, temperature: null }],
    },
    slots: [
      {
        index: 1,
        unit: 0,
        loaded: true,
        material: "PLA",
        color: "#1040AA",
        remaining: 42,
        tag: { kind: "bambu_rfid", value: "fixture-tag" },
        filament: {
          name: null,
          color_name: null,
          id: null,
          nozzle_min: 200,
          nozzle_max: 215,
          k: 0.02,
          brand: null,
          bed_min: null,
          bed_max: null,
          density: null,
          cataloged: false,
        },
      },
    ],
  });
  (await http.next()).respond([reported]);
  const answer = await list.when((value) => value.status === "ready");
  if (answer.status !== "ready" || !answer.data[0]?.slots?.[0]) throw new Error("Expected the reported filament slot");
  expect(filamentRows(answer.data[0].slots[0])).toEqual([
    ["Material", "PLA"],
    ["Color", "#1040AA"],
    ["Nozzle", "200–215°"],
    ["Pressure advance (K)", "0.020"],
  ]);
  expect(toolheadReadings(answer.data[0]).map(({ label, value, target }) => [label, value, target])).toEqual([
    ["T1", 218, 220],
  ]);
});

test("a successful HTTP response with incomplete printer data does not replace the fleet", async () => {
  const { http, list } = fleetRuntime();
  (await http.next()).respond([
    { ...atlas, toolheads: [{ label: "T1", temperature: null, target: "220", active: true }] },
  ]);
  expectFailure(await list.when((answer) => answer.status === "failed"), 200);
  list.retry();
  (await http.next()).respond([atlas]);
  await list.when((answer) => answer.status === "ready");
  expect(list.latest()).toEqual(ready([atlas]));
});

test("the model catalog comes from the host API, accepts an unknown brand, and does not follow fleet reset", async () => {
  const { events, http, runtime, list } = await connected();
  const models = observe(runtime, modelsResource);
  const catalog: PrinterModel[] = [u1Model, { ...u1Model, id: "other-moonraker", brand: null, drawing: "single" }];
  (await http.next("/api/printer-models")).respond(catalog);
  await models.when((answer) => answer.status === "ready");
  const before = http.calls.length;
  events.connection("reset");
  (await http.next()).respond([bench]);
  await list.when((answer) => answer.status === "ready" && answer.data[0]?.id === bench.id);
  expect(models.latest()).toEqual({ status: "ready", data: catalog });
  expect(http.calls.slice(before).map(({ url }) => url)).toEqual([fleetUrl]);
});
