import { expect } from "bun:test";
import { BrowserRuntime, type FetchApi } from "@prism3d/shared/runtime";
import { fireEvent, screen, within } from "@testing-library/dom";
import type { SectionContext } from "../../../../../../../shared/web/src/settings";
import { element } from "../settings";

customElements.define("filament-settings", element);

export const clients = "/api/filament/clients";
export const addresses = "/api/filament/spoolman/addresses";
export const devices = "/api/filament/tailscale/devices";
export const choices = "/api/ai/models/invoice";
export const providers = "/api/ai/providers";
export const modelPath = (id: string) => `${providers}/${id}/models`;

export const admin = { epoch: 1, access: { role: "admin", profile: "fixture", version: 1 } } as const;
export const member = {
  epoch: 2,
  access: { role: "member", profile: "member", version: 1, printer_ids: null },
} as const;

const runtimes = new Set<BrowserRuntime>();
export function reset() {
  document.body.replaceChildren();
  for (const runtime of runtimes) runtime.setSession(null);
  runtimes.clear();
}

export const status = (status: number) => new Response(null, { status });
export const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
export const findButton = (name: string | RegExp) => screen.findByRole<HTMLButtonElement>("button", { name });
export const click = (name: string | RegExp) => fireEvent.click(button(name));
export const heading = (name: string) => screen.findByRole("heading", { name });
export const card = (name: string) => within(screen.getByRole("region", { name }));

export function enter(name: string, value: string) {
  const field = screen.getByRole<HTMLInputElement>("textbox", { name });
  fireEvent.input(field, { target: { value } });
  return field;
}

export function submit(name: string) {
  const form = button(name).form;
  if (!form) throw new Error(`No form for ${name}`);
  fireEvent.submit(form);
}

type Request = { url: string; method: string; body: unknown; signal: AbortSignal | null | undefined };
type Route = (request: Request) => Response | Promise<Response>;

/** Real element and runtime, with only the service transport substituted. */
export function mount(options: Partial<SectionContext> = {}, initial: Record<string, Route> = {}) {
  const sent: Request[] = [];
  const available: boolean[] = [];
  const navigations: string[] = [];
  const routes = new Map<string, Route>(
    Object.entries({
      [`GET ${clients}`]: () => Response.json({ clients: [] }),
      [`GET ${addresses}`]: () => Response.json({ addresses: [] }),
      [`GET ${choices}`]: () => Response.json({ preferred: null, backup: null }),
      [`GET ${providers}`]: () => Response.json({ providers: [], keeps_keys: true }),
      ...initial,
    }),
  );
  const fetch: FetchApi = async (url, init) => {
    const method = init.method ?? "GET";
    const request = {
      url,
      method,
      body: typeof init.body === "string" ? JSON.parse(init.body) : null,
      signal: init.signal,
    };
    sent.push(request);
    return routes.get(`${method} ${url}`)?.(request) ?? status(404);
  };
  const runtime = new BrowserRuntime({
    installed: [
      { id: "filament", apiBase: "/api/filament/" },
      { id: "host", apiBase: "/api/" },
    ],
    ingressPath: options.ingressPath ?? "",
    fetch,
  });
  runtimes.add(runtime);
  let context: SectionContext = {
    session: admin,
    installed: [{ id: "filament", settingsSections: ["filament"] }],
    ingressPath: "",
    standaloneFilament: false,
    climate: true,
    invoiceAi: false,
    visible: true,
    policy: "required",
    reportAvailable: (value) => available.push(value),
    reportPolicy: () => {},
    navigate: (href) => navigations.push(href),
    returnUrl: new URL("http://localhost/settings?category=filament"),
    ...options,
  };
  runtime.setSession(context.session);
  const shown = new element();
  shown.runtime = runtime;
  shown.settings = context;
  document.body.append(shown);
  return {
    shown,
    sent,
    available,
    navigations,
    runtime,
    routes,
    requests: (method: string, path: string) => sent.filter(({ method: used, url }) => used === method && url === path),
    async change(change: Partial<SectionContext>) {
      context = { ...context, ...change };
      if (change.session) runtime.setSession(change.session);
      shown.settings = context;
      await shown.updateComplete;
      expect(shown.hidden).toBe(!context.visible);
    },
  };
}
