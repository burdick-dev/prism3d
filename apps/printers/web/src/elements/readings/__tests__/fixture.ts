import { expect } from "bun:test";
import { type BrowserRuntime, installRuntime } from "@prism3d/shared/runtime";
import { fireEvent, within } from "@testing-library/dom";
import { LitElement } from "lit";
import { type NozzleInfo, noDetails } from "../../../fleet-data/details";
import { personalPrinter } from "../../../fleet-data/fleet-printer";
import type { Printer, PrinterModel } from "../../../fleet-data/printers";
import { element } from "../readings";

customElements.define("printers-readings", element);

export const model: PrinterModel = {
  id: "snapmaker-u1",
  name: "Snapmaker U1",
  description: "Fixture model",
  protocol: "moonraker",
  drawing: "toolchanger",
};

export const bambu: PrinterModel = {
  id: "bambu-h2c",
  name: "Bambu Lab H2C",
  description: "Fixture model",
  protocol: "bambu",
  drawing: "enclosed",
};

export const nozzle: NozzleInfo = {
  diameter: 0.4,
  material: "Hardened steel",
  flow: "High flow",
  wear: null,
  max_temp: null,
  serial: null,
  filament: null,
  filament_id: "GFB00",
  filament_color: null,
};

export function printer(overrides: Partial<Printer> = {}): Printer {
  return {
    id: "1",
    name: "Fixture",
    address: "http://printer.invalid",
    status: "connected",
    job_state: "standby",
    job_name: "",
    job_progress: 0,
    nozzle_temp: null,
    bed_temp: 31,
    model,
    chamber_temp: null,
    print_duration: null,
    remaining_seconds: null,
    light_on: null,
    has_token: false,
    toolheads: [{ label: "T1", temperature: 38, active: true, target: 0, nozzle }],
    slots: [
      {
        index: 1,
        loaded: true,
        material: "ABS",
        color: "#1A1A1C",
        filament: { name: "ABS Black", color_name: "Black", id: "GFB00", nozzle_min: 240, nozzle_max: 270, k: null },
      },
    ],
    settable: ["T1", "bed"],
    details: {
      ...noDetails,
      fans: [
        { label: "Part", percent: 40, id: "1" },
        { label: "Heatbreak", percent: 100 },
      ],
    },
    ...overrides,
  };
}

export const personal = () =>
  personalPrinter(
    {
      id: "printer",
      account_id: "account",
      revision: "fixture",
      name: "Private printer",
      state: "IDLE",
      online: true,
      connection: "Prusa Connect",
      location: null,
      model: "CORE One",
      checked_at: "2025-01-01T01:02:03Z",
      telemetry: { nozzle_temperature_c: 26, bed_temperature_c: 23, bed_target_temperature_c: 0 },
    },
    null,
  );

const lifetimes: { runtime: BrowserRuntime; frame: HTMLIFrameElement }[] = [];

export async function cleanReadings() {
  for (const lifetime of lifetimes.splice(0)) {
    const body = lifetime.frame.contentDocument?.body;
    const mounted = Array.from(body?.querySelectorAll("*") ?? []).filter(
      (node): node is LitElement => node instanceof LitElement,
    );
    body?.replaceChildren();
    lifetime.runtime.setSession(null);
    await Promise.all(mounted.map((node) => node.updateComplete));
    lifetime.frame.remove();
  }
}

interface Placement {
  readonly owner: string;
  readonly tag: string;
  readonly node: HTMLElement;
}

export function mount(
  shown: Printer | undefined,
  options: {
    control?: boolean;
    edit?: boolean;
    respond?: (body: unknown) => Response | Promise<Response>;
    history?: boolean;
  } = {},
) {
  const { doc, frame } = fixtureDocument();
  const writes: unknown[] = [];
  const publications: Placement[] = [];
  const runtime = installRuntime(doc, {
    installed: [{ id: "printers", apiBase: "/api/printers/" }],
    fetch: async (url, init) => {
      if (init.method !== "POST" || url !== "/api/printers/1/controls")
        throw new Error(`Unexpected fixture request: ${url}`);
      const body: unknown = typeof init.body === "string" ? JSON.parse(init.body) : null;
      writes.push(body);
      return options.respond?.(body) ?? new Response(null, { status: 204 });
    },
    placeElement: async (owner, tag) => {
      if (options.history === false) throw new Error("Publication unavailable");
      // The loader boundary captures the public placement; the history suite owns graph behavior.
      const node = doc.createElement(tag);
      publications.push({ owner, tag, node });
      return node;
    },
  });
  runtime.setSession({ epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } });
  lifetimes.push({ frame, runtime });
  const readings = doc.createElement("printers-readings");
  if (!(readings instanceof element)) throw new Error("Readings did not upgrade");
  readings.printer = shown;
  readings.canControl = options.control ?? true;
  readings.canEdit = options.edit ?? false;
  doc.body.append(readings);
  const screen = within(doc.body);
  return { document: doc, element: readings, screen, writes, publications };
}

function fixtureDocument() {
  const frame = document.createElement("iframe");
  const settings = Reflect.get(window, "happyDOM").settings;
  const previous = settings.enableIframePageLoading;
  settings.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    settings.enableIframePageLoading = previous;
  }
  const doc = frame.contentDocument;
  const registry = frame.contentWindow?.customElements;
  if (!doc || !registry) throw new Error("Could not open the readings fixture document");
  // The preload's modules ran in the test window, not the iframe's custom-element registry.
  for (const tag of [
    "printers-readings",
    "printers-reading-tile",
    "printers-reading-panel",
    "printers-reading-nozzle",
    "printers-reading-target",
    "printers-reading-duct",
  ]) {
    const registered = customElements.get(tag);
    if (!registered) throw new Error(`Fixture tag not registered: ${tag}`);
    registry.define(tag, registered);
  }
  return { doc, frame };
}

export type View = ReturnType<typeof mount>;

export async function openPanel(view: View, tile: RegExp, title: string) {
  const trigger = await view.screen.findByRole<HTMLButtonElement>("button", { name: tile });
  trigger.click();
  const panel = await view.screen.findByRole("dialog", { name: title });
  expect(trigger.getAttribute("aria-expanded")).toBe("true");
  return { panel: within(panel), trigger };
}

export async function openSetter(view: View, tile: RegExp, title: string, unit: "temperature" | "speed") {
  const { panel, trigger } = await openPanel(view, tile, title);
  const fold = panel.getByRole("button", { name: unit === "speed" ? "Details" : "Details and Set temperature" });
  fireEvent.click(fold);
  const form = await panel.findByRole("form", { name: `Set ${unit}` });
  return { panel, trigger, fold, form, setter: within(form) };
}

export function input(field: HTMLInputElement, value: string) {
  fireEvent.input(field, { target: { value } });
}

export function result(error: string, status: number) {
  return Response.json({ error }, { status });
}
