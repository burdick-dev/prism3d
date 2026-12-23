import { afterEach } from "bun:test";
import { type FetchApi, installRuntime } from "@prism3d/shared/runtime";
import { fireEvent, within } from "@testing-library/dom";
import type { SectionContext } from "../../../../../../../shared/web/src/settings";
import "../section";

export const connectionPath = "/api/settings/home-assistant";
export const climatePath = "/api/filament/place-climate";
export const powerPath = `${connectionPath}/power`;
export const provider = "https://home-assistant.example";
export const saved = { url: provider, token_saved: true, revision: "connection-1", status: { state: "connected" } };
export const empty = { url: null, token_saved: false };
const admin: SectionContext["session"] = { epoch: 1, access: { role: "admin", profile: "ada", version: 1 } };

type Handler = (init: RequestInit, url: URL) => Response | Promise<Response>;

const owner = (id: string) => ({ id, settingsSections: [] });
let teardown: (() => Promise<void>) | undefined;
afterEach(async () => {
  await teardown?.();
  teardown = undefined;
});

export function mount(options: Partial<SectionContext> = {}) {
  const context: SectionContext = {
    session: admin,
    installed: [owner("printers"), owner("filament")],
    ingressPath: "",
    standaloneFilament: false,
    climate: true,
    invoiceAi: true,
    visible: true,
    policy: "required",
    returnUrl: new URL("http://localhost/settings"),
    reportAvailable: () => {},
    reportPolicy: () => {},
    navigate: () => {},
    ...options,
  };
  // A local srcdoc has its own document and never loads a page over the network.
  const frame = document.createElement("iframe");
  frame.srcdoc = "<!doctype html><html><body></body></html>";
  document.body.append(frame);
  const doc = frame.contentDocument;
  const view = frame.contentWindow;
  if (!doc || !view) throw new Error("The test DOM did not create a srcdoc document");
  for (const tag of ["settings-home-assistant", "settings-ha-sensors"]) {
    const definition = customElements.get(tag);
    if (!definition) throw new Error(`The section did not register ${tag}`);
    // happy-dom associates a registered prototype with its realm. Do not
    // overwrite the registration used by other suites in the main document.
    view.customElements.define(tag, class extends definition {});
  }
  const routes = new Map<string, Handler>();
  const requests: { method: string; path: string; query: string; body: unknown }[] = [];
  const unmatched: string[] = [];
  const fetch: FetchApi = async (href, init) => {
    const url = new URL(href, "http://localhost");
    const method = init.method ?? "GET";
    const key = `${method} ${url.pathname}`;
    const body: unknown = typeof init.body === "string" ? JSON.parse(init.body) : null;
    requests.push({ method, path: url.pathname, query: url.search, body });
    const handler = routes.get(key);
    if (handler) return handler(init, url);
    unmatched.push(key);
    return new Response(null, { status: 404 });
  };
  const runtime = installRuntime(doc, {
    installed: [
      { id: "host", apiBase: "/api/" },
      ...context.installed.map(({ id }) => ({ id, apiBase: `/api/${id}/` })),
    ],
    ingressPath: context.ingressPath,
    fetch,
  });
  runtime.setSession(context.session);
  const element = doc.createElement("settings-home-assistant");
  element.settings = context;
  doc.body.append(element);
  teardown = async () => {
    element.remove();
    runtime.setSession(null);
    await element.updateComplete;
    frame.remove();
  };
  return {
    element,
    context,
    unmatched,
    requests,
    doc,
    view,
    page: within(doc.body),
    reply(method: string, path: string, handler: Handler) {
      routes.set(`${method} ${context.ingressPath}${path}`, handler);
    },
    json(path: string, body: unknown) {
      routes.set(`GET ${context.ingressPath}${path}`, () => Response.json(body));
    },
  };
}

export function button(node: HTMLElement) {
  if (!(node instanceof HTMLButtonElement)) throw new Error("Expected a button");
  return node;
}

export function field(node: HTMLElement) {
  if (!(node instanceof HTMLInputElement || node instanceof HTMLSelectElement)) throw new Error("Expected a field");
  return node;
}

export const noContent = () => new Response(null, { status: 204 });

export const source = { source: `${provider}/ha`, source_id: "generation-one" };
export const plug = {
  id: "plug",
  name: "Smart plug",
  area: "Bench",
  entities: [
    { id: "switch.plug", name: "Outlet", kind: "plug_state", state: "on", unit: null },
    { id: "sensor.watts", name: "Watts", kind: "power", state: "11", unit: "W" },
  ],
};
export const weather = {
  id: "weather",
  name: "Weather station",
  area: "Storage",
  entities: [
    { id: "sensor.humidity", name: "Humidity", kind: "humidity", state: "43", unit: "%" },
    { id: "sensor.temperature", name: "Temperature", kind: "temperature", state: "20", unit: "°C" },
    { id: "sensor.dryer_power", name: "Meter", kind: "power", state: "14", unit: "W" },
  ],
};

export const climate = {
  ...source,
  place: "SHELF",
  revision: "climate-rev",
  device_id: weather.id,
  device_name: weather.name,
  entities: { humidity: "sensor.humidity" },
};

export function connected(options?: Parameters<typeof mount>[0]) {
  const api = mount(options);
  api.json(connectionPath, saved);
  api.json(powerPath, { bindings: [] });
  api.json(climatePath, { bindings: [] });
  api.json("/api/printers", [{ id: "printer-1", name: "Prism printer" }]);
  api.json("/api/filament/places", {
    places: [
      { code: "SHELF", name: "Shelf", kind: "shelf" },
      { code: "DRYER", name: "Dryer", kind: "dryer" },
      { code: "AMS", name: "AMS", kind: "ams" },
      { code: "ROOM", name: "Room", kind: "room" },
    ],
  });
  api.json(`${connectionPath}/devices`, { ...source, devices: [plug, weather] });
  return api;
}

export async function addSensor(api: ReturnType<typeof mount>) {
  const sensors = within(await api.page.findByRole("region", { name: "Sensors" }));
  fireEvent.click(sensors.getByRole("button", { name: "Add sensor" }));
  const modal = await api.page.findByRole("dialog", { name: "Find a Home Assistant device" });
  return within(modal);
}
