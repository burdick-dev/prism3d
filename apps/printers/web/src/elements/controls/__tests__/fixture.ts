import { afterEach } from "bun:test";
import { type BrowserRuntime, installRuntime, type Session } from "@prism3d/shared/runtime";
import { within } from "@testing-library/dom";
import type { Printer } from "../../../fleet-data/printers";
import { element } from "../controls";

export const readings = "GET /api/home-assistant/power/readings";
export const plugWrite = "POST /api/home-assistant/power/1/switch";
export const controlWrite = "POST /api/printers/1/controls";
export const removal = "DELETE /api/printers/1";
export const revision = "adc27e71-032c-4aa0-8ec0-7718bb715625";
export const rebound = "0648bfe0-0dc1-49af-8038-fc580bd64d52";
export const admin: Session = { epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } };
export const member: Session = {
  epoch: 2,
  access: { role: "member", profile: "member", version: 0, printer_ids: ["1"] },
};
export const guest: Session = { epoch: 3, access: { role: "guest" } };
export const status = (code: number) => new Response(null, { status: code });
export const settle = () => new Promise<void>((resolve) => setImmediate(resolve));

export function printer(changes: Partial<Printer> = {}): Printer {
  return {
    id: "1",
    name: "U1",
    address: "http://fixture.invalid:7125",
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
    ...changes,
  };
}

export function bambu(changes: Partial<Printer> = {}) {
  return printer({
    model: { ...printer().model, id: "bambu-x1c", name: "Bambu Lab X1 Carbon", protocol: "bambu", drawing: "enclosed" },
    ...changes,
  });
}

export function plug(state: string, binding: string | null = revision, id = "1") {
  return { printer_id: id, revision: binding, plug_state: { state, unit: null }, power: { state: "9", unit: "W" } };
}

export const powers = (...rows: unknown[]) => Response.json({ readings: rows });

type Reply = (init: RequestInit) => Response | Promise<Response>;
type Options = { readonly session?: Session; readonly operable?: boolean; readonly ingressPath?: string };

const fixtures = new Set<{ runtime: BrowserRuntime; frame: HTMLIFrameElement }>();
afterEach(() => {
  for (const { runtime, frame } of fixtures) {
    frame.contentDocument?.body.replaceChildren();
    runtime.setSession(null);
    frame.remove();
  }
  fixtures.clear();
});

function openFixture() {
  const frame = document.createElement("iframe");
  // Allow the local about:blank iframe so each fixture owns its document runtime.
  const browser = Reflect.get(window, "happyDOM").settings;
  const previous = browser.enableIframePageLoading;
  browser.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    browser.enableIframePageLoading = previous;
  }
  const doc = frame.contentDocument;
  if (!doc || !frame.contentWindow) throw new Error("Could not open fixture document");
  frame.contentWindow.customElements.define("printers-controls", element);
  return { doc, frame };
}

export function mount(current: Printer, initial: Record<string, Reply> = {}, options: Options = {}) {
  const { doc, frame } = openFixture();
  const calls: { path: string; body: unknown }[] = [];
  const routes = new Map(Object.entries(initial));
  const runtime = installRuntime(doc, {
    installed: [
      { id: "host", apiBase: "/api/" },
      { id: "printers", apiBase: "/api/printers/" },
    ],
    ingressPath: options.ingressPath ?? "",
    fetch: async (url, init) => {
      const path = `${init.method ?? "GET"} ${url}`;
      const body: unknown = typeof init.body === "string" ? JSON.parse(init.body) : undefined;
      calls.push({ path, body });
      return routes.get(path)?.(init) ?? (path === readings ? powers() : status(404));
    },
  });
  runtime.setSession(options.session ?? admin);
  fixtures.add({ runtime, frame });

  function add(value: Printer, operable = options.operable ?? true) {
    const card = doc.createElement("printers-controls");
    if (!(card instanceof element)) throw new Error("Fixture did not construct printers-controls");
    card.printer = value;
    card.operable = operable;
    doc.body.append(card);
    return card;
  }

  const card = add(current);
  return {
    card,
    doc,
    runtime,
    add,
    screen: within(card),
    route: (path: string, handler: Reply) => routes.set(path, handler),
    sent: (path: string) => calls.filter((call) => call.path === path).map(({ body }) => body),
    writes: () => calls.filter(({ path }) => !path.startsWith("GET ")),
  };
}
