import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-admin";
import { noDetails } from "../data/details";
import type { Printer } from "../data/printers";
import { WorkshopScreen } from "../screen";
import { printer, x1cModel } from "./fixtures";
import { workshop } from "./workshop-api";

const controlPath = "/api/printers/1/controls";
const atlas = printer({
  name: "Atlas",
  model: x1cModel,
  connection_revision: "21090142-e0ce-44dd-8b2b-21ce5bfedfea",
  light_on: false,
  camera: { kind: "mjpeg", shown: "http://printer.example/camera" },
  bed_temp: 56,
  settable: ["bed"],
  job_state: "printing",
  job_progress: 0.62,
  slots: [{ index: 1, material: "PLA", color: "#FF0000", loaded: true }],
  details: {
    ...noDetails,
    fans: [{ label: "Part", percent: 60, id: "part" }],
    air_duct: { mode: 0, modes: [0, 1] },
  },
});
const verified = { ...atlas, bambu_controls: "verified", developer_mode: "on" } as const;

function open(access: Pick<Printer, "bambu_controls" | "developer_mode">) {
  const api = workshop([{ ...atlas, ...access }]);
  const changes = api.stream("/api/printers/events");
  api.route(`POST ${controlPath}`, { status: 204 });
  api.route("GET /api/filament/printer-slot", { body: { spool: null, placed: null, place: null } });
  api.route("GET /api/home-assistant/power/readings", {
    body: {
      readings: [
        {
          printer_id: "1",
          revision: "adc27e71-032c-4aa0-8ec0-7718bb715625",
          plug_state: { state: "on", unit: null },
          power: { state: "126", unit: "W" },
        },
      ],
    },
  });
  const view = render(<WorkshopScreen />);
  const controls = () => api.sent("POST", controlPath).map(({ body }) => body);
  const report = (printer: Printer) => {
    api.route("GET /api/printers", { body: [printer] });
    return act(async () => changes.send("printer", printer));
  };
  return { api, changes, view, controls, report, user: userEvent.setup() };
}

test("monitoring keeps telemetry and plug power while disabling printer commands", async () => {
  const { api, user } = open({ bambu_controls: "monitoring_only", developer_mode: "unverified" });
  const status = await screen.findByRole("button", { name: "Monitoring only · Developer Mode not verified" });
  expect(screen.getByText("62%")).toBeTruthy();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Pause" }).disabled).toBe(true);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Stop" }).disabled).toBe(true);
  expect(screen.getByRole<HTMLButtonElement>("switch", { name: "Light on Atlas" }).disabled).toBe(true);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Air duct: Heating" }).disabled).toBe(true);
  expect((await screen.findByRole<HTMLButtonElement>("switch", { name: "Plug power for Atlas" })).disabled).toBe(false);

  await user.click(screen.getByRole("button", { name: /Bed 56°/ }));
  const bed = within(screen.getByRole("dialog", { name: "Bed" }));
  expect(bed.getByText("Monitoring only", { exact: true })).toBeTruthy();
  expect(bed.queryByText(/Set temperature/)).toBeNull();
  await user.keyboard("{Escape}");
  await user.click(status);
  expect(screen.getByRole("heading", { name: "Edit printer" })).toBeTruthy();
  expect(api.sent("POST", controlPath)).toHaveLength(0);
});

test("only the explicit light action sends a command for a manually enabled camera", async () => {
  const { api, user } = open({ bambu_controls: "manual", developer_mode: "unverified" });
  expect(await screen.findByText("Not verified by Prism3D")).toBeTruthy();
  const camera = screen.getByRole("button", { name: "Camera on Atlas" });
  await user.click(camera);
  const feed = within(screen.getByRole("region", { name: "Atlas camera" }));
  expect(feed.getByRole("img", { name: "Live camera" })).toBeTruthy();
  expect(api.sent("POST", controlPath)).toHaveLength(0);
  await user.click(feed.getByRole("button", { name: "Light" }));
  expect(api.sent("POST", controlPath).map(({ body }) => body)).toEqual([{ control: "light_on", automatic: false }]);
  await user.click(camera);
  expect(api.sent("POST", controlPath)).toHaveLength(1);
});

test.each(["close", "unmount"] as const)(
  "camera %s releases a pending activation only after acceptance",
  async (end) => {
    const { api, view, controls, user } = open(verified);
    const activation = Promise.withResolvers<{ status: number }>();
    api.route(`POST ${controlPath}`, () => (controls().length === 1 ? activation.promise : { status: 204 }));

    const camera = await screen.findByRole("button", { name: "Camera on Atlas" });
    await user.click(camera);
    if (end === "close") await user.click(camera);
    else view.unmount();
    expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
    expect(controls()).toEqual([{ control: "light_on", automatic: true }]);

    await act(async () => activation.resolve({ status: 204 }));
    expect(controls()).toEqual([
      { control: "light_on", automatic: true },
      { control: "light_off", automatic: true },
    ]);
  },
);

test.each([
  ["a refused", /Automatic printer controls are unavailable/],
  ["an unacknowledged", /The connection was lost/],
] as const)(
  "closing a feed after %s light-on leaves a light switched on by someone else alone",
  async (failure, notice) => {
    const { api, controls, report, user } = open(verified);
    api.route(`POST ${controlPath}`, () => {
      if (failure === "an unacknowledged") throw new TypeError("Network error");
      return { status: 409, body: { error: "bambu_automatic" } };
    });
    const camera = await screen.findByRole("button", { name: "Camera on Atlas" });
    await user.click(camera);
    expect(await screen.findByText(notice)).toBeTruthy();

    api.route(`POST ${controlPath}`, { status: 204 });
    await report({ ...verified, light_on: true });
    await screen.findByRole("switch", { name: "Light on Atlas", checked: true });
    await user.click(camera);
    expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
    expect(controls()).toEqual([{ control: "light_on", automatic: true }]);
  },
);

test("pending light cleanup does not target a verified replacement with the same printer ID", async () => {
  const { api, controls, report, user } = open(verified);
  const activation = Promise.withResolvers<{ status: number }>();
  api.route(`POST ${controlPath}`, () => (controls().length === 1 ? activation.promise : { status: 204 }));
  const camera = await screen.findByRole("button", { name: "Camera on Atlas" });
  await user.click(camera);
  await user.click(camera);
  await report({
    ...verified,
    connection_revision: "973e93fa-9c64-46f7-8dd9-6d872bb6c689",
    light_on: true,
  });
  await screen.findByRole("switch", { name: "Light on Atlas", checked: true });

  await act(async () => activation.resolve({ status: 204 }));
  expect(controls()).toEqual([{ control: "light_on", automatic: true }]);
});

test("camera cleanup does not trust the old binding after a failed fleet read", async () => {
  const { api, changes, controls, user } = open(verified);
  const camera = await screen.findByRole("button", { name: "Camera on Atlas" });
  api.route("GET /api/printers", { status: 500 });
  await user.click(camera);
  await screen.findByText("The printer list could not be read.");
  await act(async () =>
    changes.send("printer", {
      ...verified,
      connection_revision: "973e93fa-9c64-46f7-8dd9-6d872bb6c689",
      light_on: true,
    }),
  );
  await user.click(camera);
  expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
  expect(controls()).toEqual([{ control: "light_on", automatic: true }]);
});

test("closing after verification is lost neither sends manual cleanup nor retries on recovery", async () => {
  const { controls, report, user } = open(verified);
  const camera = await screen.findByRole("button", { name: "Camera on Atlas" });
  await user.click(camera);
  await waitFor(() => expect(controls()).toEqual([{ control: "light_on", automatic: true }]));
  await report({ ...verified, bambu_controls: "manual", developer_mode: "unverified", light_on: true });
  expect(await screen.findByText("Not verified by Prism3D")).toBeTruthy();
  await user.click(camera);
  await report({ ...verified, light_on: true });
  await screen.findByRole("switch", { name: "Light on Atlas", checked: true });
  expect(controls()).toEqual([{ control: "light_on", automatic: true }]);
});

test("a monitoring card keeps fan and filament details read-only and offers Edit printer from the details", async () => {
  const { user } = open({ bambu_controls: "monitoring_only", developer_mode: "off" });
  await user.click(await screen.findByRole("button", { name: /Part 60%/ }));
  const fan = within(screen.getByRole("dialog", { name: "Part fan" }));
  expect(fan.getByText("Monitoring only")).toBeTruthy();
  expect(fan.queryByText("Set speed")).toBeNull();
  await user.keyboard("{Escape}");
  await user.click(screen.getByRole("button", { name: "1 PLA" }));
  const filament = within(screen.getByRole("region", { name: "Filament in Slot 1" }));
  expect(filament.getByText("Monitoring only")).toBeTruthy();
  expect(filament.queryByRole("link", { name: /Add a spool/ })).toBeNull();
  await user.click(filament.getByRole("button", { name: "Open Edit printer" }));
  expect(screen.getByRole("heading", { name: "Edit printer" })).toBeTruthy();
});

test("Compact keeps the monitoring explanation and Cameras offers a way to reach the full card", async () => {
  const { api, user } = open({ bambu_controls: "monitoring_only", developer_mode: "off" });
  const status = { name: "Monitoring only · Developer Mode is off" };
  await user.click(await screen.findByRole("button", { name: "Compact" }));
  expect(screen.getByRole("button", status)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cameras" }));
  expect((await screen.findByRole<HTMLButtonElement>("button", { name: "Light" })).disabled).toBe(true);
  expect(screen.queryByRole("button", status)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Show full card and controls, Atlas" }));
  expect(screen.getByRole("button", status)).toBeTruthy();
  expect(api.sent("POST", controlPath)).toHaveLength(0);
});

test("a saved Bambu printer with no access state is shown as unverified, not writable", async () => {
  open({});
  expect(await screen.findByRole("button", { name: "Monitoring only · Developer Mode not verified" })).toBeTruthy();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Pause" }).disabled).toBe(true);
});
