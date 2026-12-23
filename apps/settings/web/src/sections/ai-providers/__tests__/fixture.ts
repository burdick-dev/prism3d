import { afterEach } from "bun:test";
import { type BrowserRuntime, installRuntime } from "@prism3d/shared/runtime";
import { fireEvent, within } from "@testing-library/dom";
import type { Provider } from "../provider-data";
import { SettingsAiProviders } from "../section";

type Settings = NonNullable<SettingsAiProviders["settings"]>;
type Call = {
  readonly method: string;
  readonly path: string;
  readonly body: unknown;
  readonly credentials: RequestCredentials | undefined;
};
type Reply = (call: Call) => Promise<Response> | Response;

export const list = "/api/ai/providers";
export const start = "/api/ai/chatgpt/sign-in";
export const finish = `${start}/finish`;
export const pasted = "http://127.0.0.1:1455/auth/callback?code=fixture-code&state=fixture-state";
export const key = "fixture-api-key";
export const session: Settings["session"] = { epoch: 1, access: { role: "admin", profile: "a", version: 1 } };
export const member: Settings["session"] = {
  epoch: 2,
  access: { role: "member", profile: "m", version: 1, printer_ids: null },
};
export const anthropic: Provider = {
  id: "p1",
  kind: "anthropic",
  address: null,
  confirmed_host: null,
  has_key: true,
  shared: false,
  updated_at: "2026-12-19T10:00:00Z",
};
export const ollama: Provider = {
  ...anthropic,
  id: "p2",
  kind: "openai_compatible",
  address: "http://ollama:11434/v1",
  confirmed_host: "ollama:11434",
  has_key: false,
  shared: true,
};
export const chatgpt: Provider = { ...anthropic, id: "p3", kind: "chatgpt" };

const mounted = new Map<SettingsAiProviders, { runtime: BrowserRuntime; frame: HTMLIFrameElement }>();
afterEach(() => {
  for (const [element, { runtime, frame }] of mounted) {
    element.remove();
    runtime.setSession(null);
    frame.remove();
  }
  mounted.clear();
});

export function fixture(overrides: Partial<Settings> = {}, installed = true) {
  // A blank srcdoc gives Testing Library a real window without fetching anything
  // or putting this fixture's runtime on the suite's shared document.
  const frame = document.createElement("iframe");
  frame.srcdoc = "<!doctype html><title>AI providers test</title>";
  document.body.append(frame);
  const doc = frame.contentDocument;
  if (!doc) throw new Error("Expected a fixture document");
  const routes = new Map<string, Reply>();
  const calls: Call[] = [];
  const unexpected: Call[] = [];
  const navigations: string[] = [];
  const availability: boolean[] = [];
  const settings: Settings = {
    session,
    installed: [],
    ingressPath: "",
    standaloneFilament: false,
    climate: false,
    invoiceAi: true,
    visible: true,
    policy: "open",
    returnUrl: new URL("https://workshop.invalid/settings"),
    reportAvailable: (available) => availability.push(available),
    reportPolicy: () => {},
    navigate: (path) => navigations.push(path),
    ...overrides,
  };
  const runtime = installRuntime(doc, {
    installed: installed ? [{ id: "host", apiBase: "/api/" }] : [],
    ingressPath: settings.ingressPath,
    fetch: async (path, init) => {
      const call: Call = {
        method: init.method ?? "GET",
        path,
        body: typeof init.body === "string" ? JSON.parse(init.body) : undefined,
        credentials: init.credentials,
      };
      calls.push(call);
      const route = routes.get(`${call.method} ${path}`);
      if (route) return route(call);
      unexpected.push(call);
      return new Response(null, { status: 500 });
    },
  });
  runtime.setSession(settings.session);
  const tag = "settings-ai-providers";
  if (customElements.get(tag) !== SettingsAiProviders) throw new Error("AI providers element not registered");
  // Happy DOM binds a constructor to its registry's window. Use a fresh subclass for each fixture.
  doc.defaultView?.customElements.define(tag, class extends SettingsAiProviders {});
  const element = doc.createElement(tag);
  if (!(element instanceof SettingsAiProviders)) throw new Error("AI providers element not created");
  element.settings = settings;
  mounted.set(element, { runtime, frame });
  const route = (method: string, path: string, reply: Reply) =>
    routes.set(`${method} ${settings.ingressPath}${path}`, reply);

  return {
    runtime,
    element,
    doc,
    settings,
    ui: within(doc.body),
    route,
    listed: (providers: readonly Provider[] = [], keeps_keys = true) => {
      route("GET", list, () => Response.json({ providers, keeps_keys }));
    },
    mount: () => doc.body.append(element),
    calls,
    unexpected,
    navigations,
    availability,
    sent: (method: string, path: string) =>
      calls
        .filter((call) => call.method === method && call.path === `${settings.ingressPath}${path}`)
        .map(({ body }) => body),
  };
}

export type Fixture = ReturnType<typeof fixture>;
export const refusal = (status: number, code: string, error = "Fixture refused the request.") =>
  Response.json({ code, error }, { status });
export const delay = () => Promise.withResolvers<Response>();

export function input(element: HTMLElement) {
  if (!(element instanceof HTMLInputElement)) throw new Error("Expected an input");
  return element;
}

export function button(element: HTMLElement) {
  if (!(element instanceof HTMLButtonElement)) throw new Error("Expected a button");
  return element;
}

export function edit(element: HTMLElement, value: string) {
  fireEvent.input(input(element), { target: { value } });
}

export const click = (element: HTMLElement) => fireEvent.click(element);

export async function choose({ ui }: Fixture, name: RegExp) {
  click(await ui.findByRole("button", { name: "Add a provider" }));
  click(await ui.findByRole("button", { name }));
}

export async function open({ ui }: Fixture, name: RegExp) {
  click(await ui.findByRole("button", { name }));
  return ui.findByRole("button", { name: "Done" });
}

export function openWithoutNavigation(link: HTMLElement) {
  link.addEventListener("click", (event) => event.preventDefault(), { once: true });
  click(link);
}
