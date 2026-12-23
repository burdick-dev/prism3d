import { BrowserRuntime } from "@prism3d/shared/runtime";
import { fireEvent, screen, within } from "@testing-library/dom";
import type { SectionContext, SettingsSession } from "../../../../../../../shared/web/src/settings";
import type { DiscoverSettings, SearchProvider } from "../../../settings/discover/api";
import { element } from "../settings";

if (!customElements.get("projects-settings")) customElements.define("projects-settings", element);

export const settingsPath = "/api/projects/discover/settings";
export const enginesPath = "/api/projects/discover/searxng";
export const testPath = "/api/projects/discover/test";
export const member: SettingsSession = {
  epoch: 1,
  access: { role: "member", profile: "reader", version: 1, printer_ids: null },
};
const unavailable = new Set<BrowserRuntime>();
export function cleanup() {
  document.body.replaceChildren();
  for (const runtime of unavailable) runtime.setSession(null);
  unavailable.clear();
}

export const provider = (id: string, name: string, saved = false): SearchProvider => ({
  id,
  name,
  key_url: null,
  terms_url: null,
  has_api_key: saved,
  key_needs_replacement: false,
  connection_revision: "1",
  connection_error: null,
  checked_at: saved ? 1_700_000_000 : null,
});
export const brave = provider("brave", "Brave Search", true);
export const tavily = provider("tavily", "Tavily");
export const searxng = provider("searxng", "SearXNG");
export const discover: DiscoverSettings = {
  providers: [searxng, brave, tavily],
  default_provider: null,
  credentials_available: true,
  communities: [
    { domain: "printables.com", name: "Printables", custom: false },
    { domain: "models.example", name: "Model Club", custom: true },
  ],
};
export const engines = { available: ["Engine one", "Engine two"], selected: ["Engine one"] };

type Reply = Response | ((init: RequestInit) => Response | Promise<Response>);
type View = { installed?: boolean; session?: SettingsSession; ingressPath?: string; visible?: boolean; hash?: string };

export function place({ installed = true, session = member, ingressPath = "", visible = true, hash = "" }: View = {}) {
  const routes = new Map<string, Reply>([
    [`GET ${ingressPath}${settingsPath}`, Response.json(discover)],
    [`GET ${ingressPath}${enginesPath}`, Response.json(engines)],
  ]);
  const requests: { method: string; url: string; body?: unknown }[] = [];
  const navigated: string[] = [];
  const availability: boolean[] = [];
  const runtime = new BrowserRuntime({
    installed: installed ? [{ id: "projects", apiBase: "/api/projects" }] : [],
    ingressPath,
    fetch: async (url, init) => {
      const method = init.method ?? "GET";
      const body = typeof init.body === "string" ? JSON.parse(init.body) : undefined;
      requests.push({ method, url, body });
      const route = routes.get(`${method} ${url}`);
      return typeof route === "function" ? route(init) : (route?.clone() ?? empty(404));
    },
  });
  unavailable.add(runtime);
  runtime.setSession(session);
  const settings: SectionContext = {
    session,
    installed: installed ? [{ id: "projects", settingsSections: ["projects-settings"] }] : [],
    ingressPath,
    standaloneFilament: false,
    climate: false,
    invoiceAi: false,
    visible,
    policy: "open",
    reportAvailable: (available) => availability.push(available),
    reportPolicy: () => {},
    navigate: (href) => navigated.push(href),
    returnUrl: new URL(`${ingressPath}/settings?category=projects${hash}`, "http://localhost"),
  };
  const tagged = document.createElement("projects-settings");
  if (!(tagged instanceof element)) throw new Error("Projects Settings did not register");
  tagged.runtime = runtime;
  tagged.settings = settings;
  document.body.append(tagged);
  return {
    runtime,
    tagged,
    requests,
    navigated,
    availability,
    route: (method: string, path: string, reply: Reply) => routes.set(`${method} ${ingressPath}${path}`, reply),
    visible: (value: boolean) => {
      tagged.settings = { ...settings, visible: value };
      return tagged.updateComplete;
    },
  };
}

export const empty = (status: number) => new Response(null, { status });
export const row = (name: string) => within(screen.getByRole("group", { name }));
export const region = (name: string) => within(screen.getByRole("region", { name }));

export function click(name: string, scope: Pick<typeof screen, "getByRole"> = screen) {
  fireEvent.click(scope.getByRole("button", { name }));
}

export function typeValue(label: string, value: string, scope: Pick<typeof screen, "getByLabelText"> = screen) {
  fireEvent.input(scope.getByLabelText(label), { target: { value } });
}

export const alertCode = async () => (await screen.findByRole("alert")).getAttribute("data-error");
