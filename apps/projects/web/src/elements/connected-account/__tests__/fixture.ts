import { expect } from "bun:test";
import { BrowserRuntime, type FetchApi } from "@prism3d/shared/runtime";
import { fireEvent, within } from "@testing-library/dom";
import type { SectionContext } from "../../../../../../../shared/web/src/settings";
import { element } from "../connected-account";

customElements.define("projects-connected-account", element);

export const path = "/api/projects/community-accounts/myminifactory";
export const settingsPath = "/settings?category=general#connected-accounts";
export const empty = { enabled: true, status: "not_connected", checked_at: null, revision: "0" };
export const connected = { ...empty, status: "connected", checked_at: 1_735_732_800, revision: "second" };
export const expired = { ...connected, status: "expired", revision: "third" };
export const authorize = "https://auth.myminifactory.com/web/authorize?response_type=code&scope=basic";

const session = { epoch: 1, access: { role: "member", profile: "fixture", version: 1, printer_ids: null } } as const;
const installed = [{ id: "projects", apiBase: "/api/projects/", settingsSections: ["connected-account"] }];

type Reply = { status?: number; body?: unknown };
type Route = Reply | Response | (() => Reply | Response | Promise<Reply | Response>);
type Request = { url: string; init: RequestInit };
const release = new Set<() => void>();

export function cleanup() {
  for (const dispose of release) dispose();
  release.clear();
}

function transport(routes: ReadonlyMap<string, Route>, requests: Request[]): FetchApi {
  return async (url, init) => {
    requests.push({ url, init });
    const route = routes.get(`${init.method ?? "GET"} ${url}`);
    if (!route) throw new Error(`Unexpected request: ${url}`);
    const answer = typeof route === "function" ? await route() : route;
    if (answer instanceof Response) return answer;
    const { status = 200, body } = answer;
    return body === undefined ? new Response(null, { status }) : Response.json(body, { status });
  };
}

function mount(container: HTMLElement, runtime: BrowserRuntime, context: SectionContext) {
  const shown = new element();
  shown.settings = context;
  shown.runtime = runtime;
  container.append(shown);
  return shown;
}

export function fixture(reply: Reply, options: Partial<SectionContext> = {}, runtimeOwners = installed) {
  const doc = document;
  const view = window;
  const container = doc.createElement("div");
  doc.body.append(container);
  const ingressPath = options.ingressPath ?? "";
  const routes = new Map<string, Route>([[`GET ${ingressPath}${path}`, reply]]);
  const requests: Request[] = [];
  const runtime = new BrowserRuntime({
    installed: runtimeOwners,
    ingressPath,
    fetch: transport(routes, requests),
    openChanges: () => {
      throw new Error("Projects does not publish a change stream");
    },
  });
  runtime.setSession(options.session ?? session);
  // Keep all navigation in the fixture; the live provider is never contacted.
  const assign = view.location.assign;
  const providerNavigation: string[] = [];
  const loginNavigation: string[] = [];
  view.location.assign = (url) => {
    const href = String(url);
    if (href.startsWith("/login?")) loginNavigation.push(href);
    else providerNavigation.push(href);
  };
  const returnUrl = options.returnUrl ?? new URL(settingsPath, window.location.origin);
  view.history.replaceState(null, "", ingressPath + settingsPath);
  const context: SectionContext = {
    session,
    installed,
    ingressPath,
    standaloneFilament: false,
    climate: false,
    invoiceAi: false,
    visible: true,
    policy: "required",
    reportAvailable: () => {},
    reportPolicy: () => {},
    navigate: () => {},
    returnUrl,
    ...options,
  };
  let shown = mount(container, runtime, context);
  release.add(() => {
    shown.remove();
    runtime.setSession(null);
    view.location.assign = assign;
    container.remove();
    view.history.replaceState(null, "", "/");
  });
  const ui = within(container);
  const row = () => within(ui.getByRole("group", { name: "MyMiniFactory" }));
  return {
    doc,
    view,
    shown,
    context,
    runtime,
    ui,
    row,
    requests,
    providerNavigation,
    loginNavigation,
    route: (action: "read" | "connect" | "test" | "disconnect", route: Route) =>
      routes.set(action === "read" ? `GET ${ingressPath}${path}` : `POST ${ingressPath}${path}/${action}`, route),
    writes: () => requests.filter(({ init }) => init.method === "POST"),
    dialog: async (name: string) => {
      const group = await ui.findByRole("group", { name: "MyMiniFactory" });
      const button = await within(group).findByRole("button", { name });
      button.focus();
      fireEvent.click(button);
      const modal = await ui.findByRole("dialog", { name: /MyMiniFactory/ });
      expect(modal).toHaveProperty("open", true);
      return within(modal);
    },
    setSettings: (change: Partial<SectionContext>) => {
      shown.settings = { ...context, ...change };
      return shown.updateComplete;
    },
    replaceVisit: (change: Partial<SectionContext> = {}) => {
      shown.remove();
      shown = mount(container, runtime, { ...context, returnUrl: new URL(view.location.href), ...change });
      return shown.updateComplete;
    },
  };
}

export function revision({ init }: Request) {
  expect(new Headers(init.headers).get("Content-Type")).toBe("application/json");
  expect(init).toMatchObject({ redirect: "error", cache: "no-store", credentials: "same-origin" });
  return JSON.parse(String(init.body));
}
