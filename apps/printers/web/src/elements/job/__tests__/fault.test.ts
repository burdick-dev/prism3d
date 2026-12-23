import { afterEach, expect, test } from "bun:test";
import { within } from "@testing-library/dom";
import { noDetails } from "../../../fleet-data/details";
import type { PrinterError } from "../../../fleet-data/errors";
import type { Printer, Slot } from "../../../fleet-data/printers";
import { cleanup, mount, printer } from "./fixture";

afterEach(cleanup);

const clogged = {
  message: "extrusion.clogged",
  category: "extrusion",
  level: "stop",
  place: "job",
  title: "Nozzle may be clogged",
  detail: "The extruder couldn't push filament. Clear the nozzle before the next print.",
  code: "HMS 0C00-0300-0002-001C",
  link: "https://e.bambulab.com/index.php?e=0C0003000002001C&s=device_hms&lang=en",
} satisfies PrinterError;
const runout: PrinterError = {
  message: "filament.ran_out",
  category: "filament",
  level: "act",
  place: "job",
  title: "Filament ran out",
  detail: "Load the same filament, then resume.",
};

test("a failed job links its Stop code and keeps Plate cleared outside the fault panel", async () => {
  const { summary } = await mount(printer({ job_state: "error", errors: [clogged] }));
  const region = summary.getByRole("region", { name: clogged.title });
  const panel = within(region);
  expect(region.getAttribute("data-level")).toBe("stop");
  expect(
    panel.getByRole("link", { name: "HMS 0C00-0300-0002-001C (opens the maker's page)" }).getAttribute("href"),
  ).toBe(clogged.link);
  expect(panel.queryByRole("button")).toBeNull();
  expect(summary.getByRole("button", { name: "Plate cleared" }).hasAttribute("disabled")).toBe(false);
  expect(summary.getByRole("status").textContent?.trim()).toBe("Stop: Nozzle may be clogged");
});

test.each<Partial<Printer>>([
  { job_state: "printing", errors: [{ ...clogged, level: "check" }] },
  { job_state: "standby", errors: [clogged] },
  { job_state: "error", plate_cleared: true, errors: [clogged] },
  { status: "unavailable", job_state: "paused", errors: [clogged] },
])("a fault outside a displayed active or ended job does not show its panel: %j", async (overrides) => {
  const { summary } = await mount(printer(overrides));
  expect(summary.queryByRole("region", { name: clogged.title })).toBeNull();
});

test("a fault takes precedence over the connection notice without replacing the live region", async () => {
  const back = printer({ job_state: "printing", offline_for: 240 });
  const { summary, update } = await mount(back);
  const live = summary.getByRole("status");
  expect(live.textContent?.trim()).toBe("Back online · offline for 4 m");
  await update({ ...back, job_state: "paused", errors: [runout] });
  expect(summary.getByRole("status")).toBe(live);
  expect(live.textContent?.trim()).toBe("Act: Filament ran out");
  expect(within(summary.getByRole("region", { name: runout.title })).queryByRole("button")).toBeNull();
});

test("a runout names the reported slot and its filament rather than giving a finish estimate", async () => {
  const slots: Slot[] = [
    {
      index: 2,
      loaded: true,
      material: "PETG",
      color: "#0055FF",
      unit: 0,
      filament: { name: null, id: null, nozzle_min: null, nozzle_max: null, k: null, color_name: "Blue" },
    },
  ];
  const { summary, update } = await mount(
    printer({
      job_state: "paused",
      remaining_seconds: 3600,
      slots,
      details: { ...noDetails, units: [{ name: "AMS 1", humidity: null, temperature: null }] },
      errors: [{ ...runout, slot: { unit: 0, index: 2 } }],
    }),
  );
  const panel = within(summary.getByRole("region", { name: runout.title }));
  expect(summary.getByText("Waiting for filament").tagName).toBe("STRONG");
  expect(summary.queryByText("1 h left")).toBeNull();
  expect(panel.getByText("AMS 1 · slot 2 · PETG Blue. Load the same filament, then resume.").tagName).toBe("P");
  await update(printer({ job_state: "paused", errors: [runout] }));
  expect(panel.getByText(runout.detail).tagName).toBe("P");
});

test("a door's Check announces when it opened; a paused job puts its raised Act fault in the panel", async () => {
  const door: PrinterError = {
    message: "enclosure.door_open",
    category: "enclosure",
    place: "door",
    level: "check",
    title: "Door is open",
    detail: "Close the door.",
  };
  const open = printer({
    job_state: "printing",
    door_opened_at: 1_765_300_320,
    details: { ...noDetails, door_open: true },
    errors: [door],
  });
  const { summary, update } = await mount(open);
  const clock = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" }).format(1_765_300_320_000);
  expect(summary.getByRole("status").textContent?.trim()).toBe(`Door opened ${clock}`);
  expect(summary.queryByRole("region", { name: "Door is open" })).toBeNull();
  await update({ ...open, job_state: "paused", errors: [{ ...door, level: "act" }] });
  expect(summary.getByRole("region", { name: "Door is open" }).getAttribute("data-level")).toBe("act");
  expect(summary.getByRole("status").textContent?.trim()).toBe("Act: Door is open");
  expect(summary.queryByText("Waiting for filament")).toBeNull();
});

test("a separately labeled reference keeps the raw maker code unlinked", async () => {
  const fault = {
    ...clogged,
    code: "0500-4016",
    link: "https://wiki.bambulab.com/en/hms/error-code",
    link_label: "Bambu error-code reference",
  };
  const { summary } = await mount(printer({ job_state: "paused", errors: [fault] }));
  const panel = within(summary.getByRole("region", { name: fault.title }));
  expect(panel.getByText(fault.code).closest("a")).toBeNull();
  expect(
    panel.getByRole("link", { name: "Bambu error-code reference (opens the maker's page)" }).getAttribute("href"),
  ).toBe(fault.link);
});

test("a paused U1 links a documented toolhead fault and leaves an undocumented code as text", async () => {
  const fault = {
    ...clogged,
    level: "act",
    code: "0002-0523-0001-0021",
    link: "https://wiki.snapmaker.com/en/snapmaker_u1/troubleshooting/u1_toolhead_2_picking_failure",
  } satisfies PrinterError;
  const { summary, update } = await mount(printer({ job_state: "paused", errors: [fault] }));
  const panel = within(summary.getByRole("region", { name: fault.title }));
  expect(panel.getByRole("link", { name: "0002-0523-0001-0021 (opens the maker's page)" }).getAttribute("href")).toBe(
    fault.link,
  );
  await update(printer({ job_state: "paused", errors: [{ ...fault, code: "0002-0523-0000-0035", link: undefined }] }));
  expect(panel.getByText("0002-0523-0000-0035").tagName).toBe("P");
  expect(panel.queryByRole("link")).toBeNull();
});

test("words reported by a printer remain text rather than markup", async () => {
  const said = "<strong>Heater did not reach its target</strong>";
  const fault = { ...clogged, said, code: "E123", link: undefined };
  const { summary } = await mount(printer({ job_state: "error", errors: [fault] }));
  const panel = within(summary.getByRole("region", { name: fault.title }));
  expect(panel.getByText(said).tagName).toBe("P");
  expect(panel.queryByRole("link")).toBeNull();
});
