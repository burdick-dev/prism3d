import { expect } from "bun:test";
import { type BrowserRuntime, installRuntime, type Session } from "@prism3d/shared/runtime";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { LitElement } from "lit";
import type { Printer, PrinterModel } from "../../../fleet-data/printers";
import { element } from "../editor";

export const moonraker: PrinterModel = {
  id: "u1",
  drawing: "toolchanger",
  name: "U1",
  protocol: "moonraker",
  description: "Four toolheads",
};
export const generic: PrinterModel = {
  id: "generic",
  drawing: "single",
  name: "Generic Klipper",
  protocol: "moonraker",
  description: "Generic model",
};
export const prusa: PrinterModel = {
  id: "prusa-xl",
  drawing: "open-toolchanger",
  name: "Prusa XL",
  protocol: "prusalink",
  description: "Open toolchanger",
};
export const bambu: PrinterModel = {
  id: "x1",
  drawing: "enclosed",
  name: "Bambu X1C",
  protocol: "bambu",
  description: "Enclosed",
};
export const models = [moonraker, generic, prusa, bambu];
export const local: Printer = {
  id: "44d2a969-31aa-4ff5-91d5-4b546fb14065",
  name: "Workshop printer",
  location: "Lab",
  address: "printer.invalid",
  model: moonraker,
  toolheads: [],
  status: "connected",
  job_state: null,
  job_name: null,
  job_progress: null,
  nozzle_temp: null,
  bed_temp: null,
  chamber_temp: null,
  print_duration: null,
  remaining_seconds: null,
  slots: null,
  light_on: null,
  has_token: true,
};
export const admin: Session = { epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } };
export const member: Session = {
  epoch: 1,
  access: { role: "member", profile: "fixture", version: 0, printer_ids: null },
};
export const status = (code: number) => new Response(null, { status: code });
const fixtures = new Set<{
  runtime: BrowserRuntime;
  frame: HTMLIFrameElement;
  control: InstanceType<typeof element>;
}>();
type Route = (init: RequestInit) => Response | Promise<Response>;

export async function cleanEditorFixtures() {
  for (const { runtime, frame, control } of fixtures) {
    const children = Array.from(control.querySelectorAll("*")).filter(
      (node): node is LitElement => node instanceof LitElement,
    );
    control.remove();
    runtime.setSession(null);
    // An installed preview can also have queued a final update on disconnect.
    await Promise.all([control, ...children].map(settleUpdates));
    frame.remove();
  }
  fixtures.clear();
}

async function settleUpdates(element: LitElement) {
  while (!(await element.updateComplete)) {
    // Lit reports false if an update schedules another update.
  }
}

export function mount({
  mode = "add",
  printer,
  routes = {},
  session = admin,
  search = "",
  placeElement,
}: {
  mode?: InstanceType<typeof element>["mode"];
  printer?: string;
  routes?: Record<string, Route>;
  session?: Session;
  search?: string;
  placeElement?: (owner: string, tag: string) => Promise<HTMLElement>;
} = {}) {
  const frame = document.createElement("iframe");
  const settings = Reflect.get(window, "happyDOM").settings;
  const previous = settings.enableIframePageLoading;
  settings.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    settings.enableIframePageLoading = previous;
  }
  const win = frame.contentWindow;
  const doc = frame.contentDocument;
  if (!doc || !win) throw new Error("Could not open isolated test document");
  // Give the isolated about:blank document the workshop pathname without loading a network URL.
  win.history.replaceState(null, "", `about:/${search}`);
  win.customElements.define("printers-editor", element);
  const control = doc.createElement("printers-editor");
  if (!(control instanceof element)) throw new Error("Could not mount printer editor");
  const responses = new Map<string, Route>(
    Object.entries<Route>({
      "GET /api/printers/": () => Response.json([local]),
      "GET /api/printer-models": () => Response.json(models),
      ...routes,
    }),
  );
  const calls: { target: string; body: unknown; url: URL; headers: Headers }[] = [];
  const streams: TestStream[] = [];
  const runtime = installRuntime(doc, {
    ...(placeElement && { placeElement }),
    installed: [
      { id: "host", apiBase: "/api/" },
      { id: "printers", apiBase: "/api/printers/" },
    ],
    fetch: async (url, init) => {
      const target = `${init.method ?? "GET"} ${url}`;
      const body: unknown = typeof init.body === "string" ? JSON.parse(init.body) : undefined;
      calls.push({ target, body, url: new URL(url, "http://localhost"), headers: new Headers(init.headers) });
      return responses.get(target)?.(init) ?? status(404);
    },
    openChanges: () => {
      const stream = new TestStream();
      streams.push(stream);
      return stream;
    },
  });
  runtime.setSession(session);
  fixtures.add({ runtime, frame, control });
  if (mode) control.setAttribute("mode", mode);
  if (printer) control.setAttribute("printer-id", printer);
  const closed: { composed: boolean; detail: unknown }[] = [];
  doc.body.addEventListener("printer-editor-close", (event) => {
    if (event instanceof CustomEvent) closed.push({ composed: event.composed, detail: event.detail });
  });
  doc.body.append(control);
  return {
    control,
    runtime,
    closed,
    win,
    doc,
    screen: within(control),
    route: (target: string, handler: Route) => responses.set(target, handler),
    requests: (target: string) => calls.filter((call) => call.target === target),
    sent: (target: string) => calls.filter((call) => call.target === target).map(({ body }) => body),
    update: (printer: Printer) => {
      for (const stream of streams)
        stream.dispatchEvent(new MessageEvent("printer", { data: JSON.stringify(printer) }));
    },
  };
}

class TestStream extends EventTarget {
  close() {}
}

export type View = ReturnType<typeof mount>;

export async function click(view: View, name: string | RegExp, role = "button") {
  const action = await view.screen.findByRole(role, { name });
  if (action instanceof HTMLButtonElement) expect(action.disabled).toBe(false);
  fireEvent.click(action);
  await view.control.updateComplete;
}

export async function submit(view: View, name: string) {
  const action = await view.screen.findByRole("button", { name });
  if (!(action instanceof HTMLButtonElement) || !action.form) throw new Error("Expected a form submit action");
  expect(action.disabled).toBe(false);
  fireEvent.submit(action.form);
  await view.control.updateComplete;
}

export function enter(view: View, label: string, value: string) {
  fireEvent.input(view.screen.getByLabelText(label), { target: { value } });
}

export async function choose(view: View, label: string, option: string | RegExp) {
  await click(view, label, "combobox");
  await click(view, option, "option");
}

export function error(view: View, code: string) {
  return waitFor(() => expect(view.screen.getByRole("alert").getAttribute("data-error")).toBe(code));
}

export async function closed(view: View, detail?: { notice: string }) {
  await waitFor(() => expect(view.closed).toEqual([{ composed: true, detail: detail ?? null }]));
}

export function deferred<T>() {
  let complete: ((value: T) => void) | undefined;
  const promise = new Promise<T>((resolve) => {
    complete = resolve;
  });
  return { promise, resolve: (value: T) => complete?.(value) };
}
