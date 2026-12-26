import type { Page } from "@playwright/test";
import type { Printer, PrinterModel, Reach } from "../../../apps/printers/web/src/fleet-data/printers";
import { printer, snapmaker, workshopApi } from "./workshop-fixture";

interface Card {
  readonly state: Reach;
  readonly printer: Printer;
}

const core: PrinterModel = {
  id: "prusa-core-one",
  name: "Prusa CORE One",
  description: "Enclosed CoreXY",
  protocol: "prusalink",
  drawing: "enclosed",
};
const mk4s: PrinterModel = {
  id: "prusa-mk4s",
  name: "Prusa MK4S",
  description: "Open frame",
  protocol: "prusalink",
  drawing: "open-frame",
};
const h2d: PrinterModel = {
  id: "bambu-h2d",
  name: "Bambu Lab H2D",
  description: "Enclosed dual nozzle",
  protocol: "bambu",
  drawing: "enclosed",
};

// The five card variants also populate every fleet filter. A finished job still needs its plate cleared.
export const cards: readonly Card[] = [
  {
    state: "finished",
    printer: printer("core", "Core", {
      model: core,
      job_state: "complete",
      job_name: "Bracket.gcode",
      job_progress: 1,
      nozzle_temp: 35,
      details: { bed_target: 60 },
      has_token: true,
    }),
  },
  {
    state: "printing",
    printer: printer("atlas", "Atlas", {
      model: h2d,
      developer_mode: "on",
      bambu_controls: "verified",
      job_state: "printing",
      job_name: "Enclosure.3mf",
      job_progress: 0.62,
      toolheads: [
        { label: "Left", temperature: 30, target: 0, active: false },
        { label: "Right", temperature: 221, target: 225, active: true },
      ],
      chamber_temp: 32,
      details: { wifi_dbm: -58, bed_target: 60 },
    }),
  },
  {
    state: "printing",
    printer: printer("u1", "U1", {
      job_state: "printing",
      job_name: "Handles.gcode",
      job_progress: 0.3,
      toolheads: ["T1", "T2", "T3", "T4"].map((label) => ({
        label,
        temperature: label === "T1" ? 210 : 30,
        target: label === "T1" ? 210 : 0,
        active: label === "T1",
      })),
    }),
  },
  {
    state: "idle",
    printer: printer("east", "East", { model: h2d, developer_mode: "on", bambu_controls: "verified", bed_temp: 24 }),
  },
  { state: "offline", printer: printer("offline", "Studio", { model: mk4s, status: "unavailable", bed_temp: 22 }) },
];

export async function openFleet(page: Page, layout: "cards" | "compact" = "cards") {
  const fleet = cards.map(({ printer }) => printer);
  await workshopApi(page, () => fleet, { models: [core, h2d, snapmaker, mk4s], layout });
  await page.goto("/");
  // Reserve the workshop frame's space in the isolated host. The real fleet still
  // chooses its columns, gutters and card sizes, including at the wide breakpoint.
  await page.addStyleTag({
    content: `
      #app { padding-inline: var(--space-16); }
      @media (width >= 720px) { #app { padding-inline: var(--space-24); } }
      @media (width >= 900px) { #app { margin-inline-start: 13.75rem; padding-inline: var(--space-40); } }
    `,
  });
}
