import { BrowserRuntime, type RuntimeOptions, type Session } from "@prism3d/shared/runtime";
import { fireEvent, screen, within } from "@testing-library/dom";
import { noDetails } from "../../../fleet-data/details";
import type { Printer, Slot } from "../../../fleet-data/printers";
import { element } from "../filament";

customElements.define("printers-filament", element);

const runtimes = new Set<BrowserRuntime>();
const mounts = new Set<InstanceType<typeof element>>();

export function clean() {
  for (const mount of mounts) mount.remove();
  mounts.clear();
  for (const runtime of runtimes) runtime.setSession(null);
  runtimes.clear();
}

export const admin: Session = { epoch: 1, access: { role: "admin", profile: "ada", version: 0 } };
export const guest: Session = { epoch: 1, access: { role: "guest" } };
export const member: Session = {
  epoch: 1,
  access: { role: "member", profile: "grace", version: 0, printer_ids: null },
};

export const ams = { ...noDetails, units: [{ name: "AMS 1", id: 0, humidity: 34, temperature: 21.9 }] };
export const slot: Slot = { index: 3, loaded: true, material: "PLA", color: "#F8F81C", unit: 0 };
export const holder: Slot = {
  index: 1,
  loaded: false,
  material: null,
  color: null,
  external: true,
  unreported: true,
  holder: "external",
};
export const place = { code: "place-a", name: "H2D Workshop A", position: 3 };
export const externalPlace = { code: "place-e", name: "Workshop External", position: null };
export const sea = { code: "SEA01", material: "PLA", color_name: "Sea", hex: "#226688", remaining_weight_grams: 523 };
export const blue = { code: "BLU01", material: "PETG", color_name: "Blue", hex: "#1F4FBF", remaining_weight_grams: 0 };

export function printer(overrides: Partial<Printer> = {}): Printer {
  return {
    id: "printer-1",
    name: "U1",
    address: "http://127.0.0.1:7125",
    status: "connected",
    job_state: "standby",
    job_name: "",
    job_progress: 0,
    nozzle_temp: null,
    bed_temp: null,
    model: {
      id: "snapmaker-u1",
      name: "Snapmaker U1",
      description: "Enclosed four-toolhead",
      protocol: "moonraker",
      drawing: "toolchanger",
    },
    toolheads: [],
    chamber_temp: null,
    print_duration: null,
    remaining_seconds: null,
    slots: null,
    light_on: null,
    has_token: false,
    ...overrides,
  };
}

export class Stream extends EventTarget {
  closed = false;
  constructor(readonly url: string) {
    super();
  }
  close() {
    this.closed = true;
  }
  emit(type: "open" | "error" | "reset") {
    this.dispatchEvent(new Event(type));
  }
  change(type: string, data: object = {}) {
    this.dispatchEvent(new MessageEvent(type, { data: JSON.stringify(data) }));
  }
}

export const lookup = "GET /api/filament/printer-slot";
export const placementReview = "6f5aec64-3187-47b5-8efe-c9702547c37e";
export const matched = (
  placed: {
    code: string;
    material: string | null;
    color_name: string | null;
    hex: string | null;
    remaining_weight_grams: number;
  } | null,
  position: typeof place | typeof externalPlace | null = externalPlace,
  review: unknown = placementReview,
) => Response.json({ spool: null, placed, place: position, placement_review: review });

type Reply = () => Response | Promise<Response>;

export function fixture(options: Partial<RuntimeOptions> & { session?: Session; routes?: Record<string, Reply> } = {}) {
  const { session = admin, routes = {}, ...runtimeOptions } = options;
  const calls: { url: URL; init: RequestInit; route: string }[] = [];
  const streams: Stream[] = [];
  const placed: { owner: string; tag: string; node: HTMLElement }[] = [];
  const runtime = new BrowserRuntime({
    installed: [
      { id: "printers", apiBase: "/api/printers/" },
      { id: "filament", apiBase: "/api/filament/" },
    ],
    async fetch(path, init) {
      const url = new URL(path, "http://localhost");
      const route = `${init.method ?? "GET"} ${url.pathname}`;
      calls.push({ url, init, route });
      return routes[route]?.() ?? new Response(null, { status: 404 });
    },
    openChanges(url) {
      const source = new Stream(url);
      streams.push(source);
      return source;
    },
    // This is the host's publication boundary, not a second Filament implementation.
    async placeElement(owner, tag) {
      const node = document.createElement(tag);
      placed.push({ owner, tag, node });
      return node;
    },
    ...runtimeOptions,
  });
  runtimes.add(runtime);
  runtime.setSession(session);
  return {
    runtime,
    calls,
    streams,
    placed,
    mount(report?: Printer, settings: { manualOnly?: boolean; canEdit?: boolean; id?: string } = {}) {
      const node = new element();
      node.runtime = runtime;
      node.printer = report;
      if (settings.id) node.setAttribute("printer-id", settings.id);
      node.manualOnly = settings.manualOnly ?? false;
      node.canEdit = settings.canEdit ?? false;
      mounts.add(node);
      document.body.append(node);
      return node;
    },
    route(path: string, reply: Reply) {
      routes[path] = reply;
    },
    sent(path: string) {
      return calls.filter((call) => call.route === path);
    },
    stream() {
      const stream = streams.find(({ url }) => url.endsWith("/filament/events"));
      if (!stream) throw new Error("Filament event stream was not opened");
      return stream;
    },
  };
}

export const panel = (name = "Filament in Slot 3 · AMS 1") => within(screen.getByRole("region", { name }));

export async function openTile(name: RegExp = /PLA/) {
  const button = await screen.findByRole("button", { name });
  fireEvent.click(button);
  return button;
}

export async function shownSpool() {
  const region = await screen.findByRole("region", { name: /^Filament in/ });
  return region.querySelector("filament-spool");
}
