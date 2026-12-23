import { afterEach, expect, test } from "bun:test";
import { BrowserRuntime, type Session } from "@prism3d/shared/runtime";
import {
  clearPlate,
  controlCameraLight,
  controlPrinter,
  home,
  jog,
  removePrinter,
  setAirDuct,
  setFan,
  setTemperature,
} from "../commands";
import type { Printer } from "../printers";
import { notices, type Outcome } from "../requests";
import { printersResource } from "../resources";
import { printer, x1cModel } from "./fixtures";
import { observe } from "./runtime-fixture";

const session: Session = { epoch: 1, access: { role: "admin", profile: "fixture", version: 1 } };
const commands = new Set<BrowserRuntime>();
const listUrl = "/api/printers/";
const machine = printer({ id: "shop/unit 1", name: "Atlas", job_ended_at: 1796758800 });
const path = "/api/printers/shop%2Funit%201";

afterEach(() => {
  for (const runtime of commands) runtime.setSession(null);
  commands.clear();
});

function transport(reply: (url: string) => Promise<Response> = async () => new Response(null, { status: 204 })) {
  const requests: { url: string; init: RequestInit; body: unknown }[] = [];
  const runtime = new BrowserRuntime({
    installed: [{ id: "printers", apiBase: listUrl }],
    openChanges: () => undefined,
    fetch: async (url, init) => {
      const body: unknown = typeof init.body === "string" ? JSON.parse(init.body) : undefined;
      requests.push({ url, init, body });
      return reply(url);
    },
  });
  runtime.setSession(session);
  commands.add(runtime);
  return { runtime, requests };
}

type Dispatch = (runtime: BrowserRuntime, shown: Printer) => Promise<Outcome>;
test.each<[Dispatch, object]>([
  [(runtime, shown) => controlPrinter(runtime, shown, "pause"), { control: "pause" }],
  [
    (runtime, shown) => setTemperature(runtime, shown, "bed", 60),
    { control: "set_temperature", heater: "bed", target: 60 },
  ],
  [(runtime, shown) => setFan(runtime, shown, "part", 75), { control: "set_fan", fan: "part", percent: 75 }],
  [(runtime, shown) => setAirDuct(runtime, shown, 1), { control: "set_air_duct", mode: 1 }],
  [(runtime, shown) => jog(runtime, shown, "z", -5), { control: "jog", axis: "z", distance: -5 }],
  [home, { control: "home" }],
])(
  "explicit controls send JSON to the real workshop printer, not a display identity: %#",
  async (dispatch, payload) => {
    const { runtime, requests } = transport();
    expect(await dispatch(runtime, machine)).toEqual({ ok: true });
    expect(requests).toMatchObject([
      {
        url: `${path}/controls`,
        init: { method: "POST", headers: { "Content-Type": "application/json" } },
        body: payload,
      },
    ]);
  },
);

test("removing a printer is bodyless and already removed reports success", async () => {
  const { runtime, requests } = transport(async () => new Response(null, { status: 404 }));
  expect(await removePrinter(runtime, machine)).toEqual({ ok: true });
  expect(requests).toMatchObject([{ url: path, init: { method: "DELETE" }, body: undefined }]);
});

test("plate clearance sends the specific finished job's timestamp, not a new machine action", async () => {
  const { runtime, requests } = transport();
  await clearPlate(runtime, machine);
  await clearPlate(runtime, { ...machine, job_ended_at: null });
  expect(requests.map(({ url, body }) => ({ url, body }))).toEqual([
    { url: `${path}/plate-cleared`, body: { ended_at: 1796758800 } },
    { url: `${path}/plate-cleared`, body: { ended_at: null } },
  ]);
});

test("a heater refusal reads the API error code; unavailable or broken responses do not report success", async () => {
  const fault = transport(async () => Response.json({ error: "heater_fault" }, { status: 422 }));
  expect(await setTemperature(fault.runtime, machine, "bed", 60)).toEqual({ ok: false, notice: notices.heaterFault });
  const broken = transport(async () => new Response("not JSON", { status: 503 }));
  expect(await setFan(broken.runtime, machine, "part", 75)).toEqual({
    ok: false,
    notice: notices.noAnswer(machine.name),
  });
  const offline = transport(async () => {
    throw new Error("offline");
  });
  expect(await home(offline.runtime, machine)).toEqual({ ok: false, notice: notices.lost });
});

test("a rejected job control re-reads the present status instead of retrying the write", async () => {
  let latest = { ...machine, job_state: "printing" };
  const { runtime, requests } = transport(async (url) => {
    if (url === listUrl) return Response.json([latest]);
    latest = { ...latest, job_state: "paused" };
    return Response.json({ error: "refused" }, { status: 409 });
  });
  const fleet = observe(runtime, printersResource);
  await fleet.when((value) => value.status === "ready");
  expect(await controlPrinter(runtime, machine, "pause")).toEqual({
    ok: false,
    notice: notices.controlRefused(machine.name),
  });
  expect(await fleet.when((value) => value.status === "ready" && value.data[0]?.job_state === "paused")).toEqual({
    status: "ready",
    data: [latest],
  });
  expect(requests.filter(({ url }) => url !== listUrl).length).toBe(1);
});

const verified: Printer = {
  ...machine,
  model: x1cModel,
  connection_revision: "verified-binding",
  developer_mode: "on",
  bambu_controls: "verified",
};
const manual: Printer = {
  ...verified,
  developer_mode: "unverified",
  bambu_controls: "manual",
};

test("manual Bambu camera controls require an explicit action; only verified bindings get automatic cleanup", async () => {
  const { runtime, requests } = transport();
  expect(await controlCameraLight(runtime, manual, "light_on", false, () => manual)).toBeNull();
  expect(await controlCameraLight(runtime, verified, "light_off", true, () => undefined)).toBeNull();
  expect(
    await controlCameraLight(runtime, verified, "light_off", true, () => ({ ...verified, connection_revision: "new" })),
  ).toBeNull();
  expect(requests).toEqual([]);
  await controlPrinter(runtime, manual, "light_on");
  await controlCameraLight(runtime, verified, "light_off", true, () => verified);
  expect(requests).toMatchObject([
    { url: `${path}/controls`, body: { control: "light_on", automatic: false } },
    { url: `${path}/controls`, init: { keepalive: true }, body: { control: "light_off", automatic: true } },
  ]);
});

test("automatic cleanup queued behind a control rechecks the current connection before sending", async () => {
  const pending = Promise.withResolvers<Response>();
  const started = Promise.withResolvers<void>();
  const { runtime, requests } = transport(async () => {
    started.resolve();
    return pending.promise;
  });
  let shown = verified;
  const user = controlPrinter(runtime, verified, "light_on");
  await started.promise;
  const cleanup = controlCameraLight(runtime, verified, "light_off", true, () => shown);
  shown = { ...verified, connection_revision: "new" };
  pending.resolve(new Response(null, { status: 204 }));
  await user;
  expect(await cleanup).toEqual({ ok: false, notice: notices.lost });
  expect(requests.map(({ body }) => body)).toEqual([{ control: "light_on", automatic: false }]);
});
