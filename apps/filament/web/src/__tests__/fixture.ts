import { afterEach, beforeEach } from "bun:test";
import { elementLoader } from "@prism3d/shared/elements";
import { type Access, type BrowserRuntime, installRuntime, runtimeFor } from "@prism3d/shared/runtime";
import userEvent from "@testing-library/user-event";
import { stylesheetReplies } from "../../../../../shared/web/__tests__/asset-api";
import { fakeApi, resetFakeApi } from "../../../../../shared/web/__tests__/fake-api";
import { appHref, isIngress } from "../app-path";

export { screen, waitFor, within } from "@testing-library/dom";
export { fakeApi } from "../../../../../shared/web/__tests__/fake-api";
export { nth } from "../../../../../shared/web/__tests__/items";

const admin: Access = { role: "admin", profile: "ada", version: 0 };
const member: Access = { role: "member", profile: "ada", version: 0, printer_ids: null };
const css = "/filament-test.css";
const loader = elementLoader((name) => {
  const job = name.split("/").at(-1);
  return import(`../elements/${job}/${job}.ts`);
});

function placeElement(owner: string, tag: string) {
  if (customElements.get(tag)) return Promise.resolve(document.createElement(tag));
  const job = tag.slice(owner.length + 1);
  return loader({ tag, module: `@prism3d/${owner}/${job}`, stylesheet: css });
}

const runtime: BrowserRuntime = installRuntime(document, {
  installed: [
    { id: "filament", apiBase: "/api/filament/" },
    { id: "host", apiBase: "/api/" },
  ],
  placeElement,
  openChanges: (address) => (typeof EventSource === "undefined" ? undefined : new EventSource(appHref(address))),
  fetch(address, init) {
    const headers = new Headers(init.headers);
    const access = runtime.session?.access;
    if (isIngress() && access && access.role !== "guest") headers.set("X-Filament-If-Profile", access.profile);
    return globalThis.fetch(appHref(address), { ...init, headers });
  },
});

let epoch = 0;
let override: BrowserRuntime["apiBase"] | undefined;

beforeEach(() => {
  stylesheetReplies.set(css, 200);
  fakeApi();
  runtime.setSession({ epoch: ++epoch, access: member });
});

afterEach(() => {
  document.body.replaceChildren();
  runtime.setSession(null);
  if (override) runtime.apiBase = override;
  resetFakeApi();
  window.history.replaceState(null, "", "/");
  window.sessionStorage.clear();
  delete document.documentElement.dataset["filamentHost"];
  delete document.documentElement.dataset["ingressPath"];
});

type Options = {
  access?: Access | "signed-out";
  standalone?: boolean;
  printers?: boolean;
  host?: boolean;
  ingress?: string;
  narrow?: boolean;
  beforeMount?: (api: ReturnType<typeof fakeApi>) => void;
};

function configure({ access = member, standalone, printers, host = true, ingress, narrow }: Options) {
  document.body.replaceChildren();
  delete document.documentElement.dataset["filamentHost"];
  delete document.documentElement.dataset["ingressPath"];
  if (ingress) {
    document.documentElement.dataset["filamentHost"] = "home-assistant";
    document.documentElement.dataset["ingressPath"] = ingress;
  }
  viewport(narrow ?? false);
  // The fixture reuses the registered document because this DOM has no import map.
  // Set installed capabilities independently of its fake responses.
  override ??= runtime.apiBase;
  const base = override.bind(runtime);
  runtime.apiBase = (owner) => {
    if (owner === "printers") return (printers ?? (!standalone && !ingress)) ? "/api/printers/" : undefined;
    if (owner === "host" && !host) return undefined;
    return base(owner);
  };
  runtime.setSession(access === "signed-out" ? null : { epoch: ++epoch, access });
}

export function viewport(narrow: boolean) {
  const view = window as unknown as { happyDOM: { setViewport(size: { width: number; height: number }): void } };
  view.happyDOM.setViewport({ width: narrow ? 390 : 1280, height: 900 });
}

export async function open(path: string, routes: Parameters<typeof fakeApi>[0] = {}, options: Options = {}) {
  configure(options);
  window.history.replaceState(null, "", appHref(path));
  const api = fakeApi(routes);
  options.beforeMount?.(api);
  const shown = await placeElement("filament", "filament-inventory");
  document.body.append(shown);
  return { api, user: userEvent.setup(), shown, runtime: runtimeFor(document) };
}

export async function mount(
  tag: string,
  routes: Parameters<typeof fakeApi>[0] = {},
  options: Options & { attributes?: Record<string, string> } = {},
) {
  configure(options);
  const api = fakeApi(routes);
  options.beforeMount?.(api);
  const element = await placeForTest(tag, (node) => {
    for (const [name, value] of Object.entries(options.attributes ?? {})) node.setAttribute(name, value);
  });
  return { api, user: userEvent.setup(), element, runtime };
}

export async function placeForTest(tag: string, inputs: (node: HTMLElement) => void = () => {}) {
  const shown = await placeElement("filament", tag);
  inputs(shown);
  document.body.append(shown);
  return shown;
}

export { admin, member };
