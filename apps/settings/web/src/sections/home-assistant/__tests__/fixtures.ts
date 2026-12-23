import { afterEach } from "bun:test";
import { type FetchApi, installRuntime } from "@prism3d/shared/runtime";
import { within } from "@testing-library/dom";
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
