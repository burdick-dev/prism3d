import { afterEach } from "bun:test";
import { type BrowserRuntime, installRuntime, type Session } from "@prism3d/shared/runtime";
import { fireEvent, within } from "@testing-library/dom";
import type { Clip, Printer } from "../library";
import { element } from "../timelapses";

const tag = "printers-timelapses";
export const path = "/api/printers/timelapses";
export const admin: Session = { epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } };
const atlas: Printer = { id: "atlas", name: "Atlas", mode: "off", bambu: true };
const bench: Printer = { id: "bench", name: "Bench", mode: "layers", bambu: false };
export const printers = [atlas, bench];
export const vase: Clip = {
  id: "vase",
  revision: "original/1+2=",
  incomplete: false,
  printer_id: atlas.id,
  printer_name: atlas.name,
  name: "Fluted vase",
  kind: "bambu",
  created_at: 1720000000,
  layers: 284,
  duration: 18,
  state: "ready",
  choices: [],
  error: null,
  render: null,
};

type Route = (init: RequestInit) => Response | Promise<Response>;
interface Call {
  readonly target: string;
  readonly init: RequestInit;
  readonly body: unknown;
}

interface Options {
  readonly view?: string;
  readonly ingress?: string;
  readonly session?: Session | null;
  readonly installed?: boolean;
  readonly initialRead?: Route;
}

const fixtures = new Map<BrowserRuntime, HTMLIFrameElement>();

afterEach(() => {
  for (const [runtime, frame] of fixtures) {
    frame.contentDocument?.body.replaceChildren();
    runtime.setSession(null);
    frame.remove();
  }
  fixtures.clear();
});

function documentFixture() {
  const frame = document.createElement("iframe");
  // Only the local about:blank fixture needs an iframe document; the app under test does not use frames.
  const settings = Reflect.get(window, "happyDOM").settings;
  const allowed = settings.enableIframePageLoading;
  settings.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    settings.enableIframePageLoading = allowed;
  }
  const doc = frame.contentDocument;
  const browser = frame.contentWindow;
  if (!doc || !browser) throw new Error("Could not create the isolated test document");
  return { frame, doc, browser };
}

export function library(clips: readonly Clip[], fleet: readonly Printer[] = printers) {
  return Response.json({ printers: fleet, clips });
}

export const status = (code: number) => new Response(null, { status: code });

export function visit(clips: readonly Clip[], options: Options = {}) {
  const { frame, doc, browser } = documentFixture();
  const calls: Call[] = [];
  const base = options.ingress ?? "";
  const route = (method: string, relative = "") => `${method} ${base}${path}${relative}`;
  const routes = new Map<string, Route>([[route("GET"), options.initialRead ?? (() => library(clips))]]);
  const runtime = installRuntime(doc, {
    installed: options.installed === false ? [] : [{ id: "printers", apiBase: "/api/printers/" }],
    ingressPath: base,
    fetch: async (url, init) => {
      const target = `${init.method ?? "GET"} ${url}`;
      const body: unknown = typeof init.body === "string" ? JSON.parse(init.body) : init.body;
      calls.push({ target, init, body });
      return routes.get(target)?.(init) ?? status(503);
    },
  });
  runtime.setSession(options.session === undefined ? admin : options.session);
  fixtures.set(runtime, frame);
  browser.customElements.define(tag, element);
  function mount(view?: string) {
    const node = doc.createElement(tag);
    if (!(node instanceof element)) throw new Error("Custom element was not registered");
    if (view !== undefined) node.setAttribute("view", view);
    doc.body.append(node);
    return node;
  }
  const node = mount(options.view);
  const screen = within(node);
  return {
    doc,
    browser,
    runtime,
    element: node,
    mount,
    screen,
    calls,
    route: (method: string, relative: string, handler: Route) => routes.set(route(method, relative), handler),
    sent: (method: string, relative = "") => calls.filter((call) => call.target === route(method, relative)),
    async click(name: string, scope = screen) {
      const control = await scope.findByRole<HTMLButtonElement>("button", { name });
      control.focus();
      control.click();
      await node.updateComplete;
      return control;
    },
    async select(name: string, value: string) {
      fireEvent.change(screen.getByRole("combobox", { name }), { target: { value } });
      await node.updateComplete;
    },
    async slide(name: string, value: number) {
      fireEvent.input(screen.getByRole("slider", { name }), { target: { value: String(value) } });
      await node.updateComplete;
    },
    async upload(file: File) {
      fireEvent.change(screen.getByLabelText("Music track"), { target: { files: [file] } });
      await node.updateComplete;
    },
  };
}

export function renderRequest(view: ReturnType<typeof visit>) {
  const request = view.sent("POST", "/vase/render").at(-1);
  if (!(request?.body instanceof FormData)) throw new Error("Expected a multipart render request");
  return { body: request.body, headers: new Headers(request.init.headers) };
}
