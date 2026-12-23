import { afterEach, expect } from "bun:test";
import { type BrowserRuntime, installRuntime, type Session } from "@prism3d/shared/runtime";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import type { Calibration, Result } from "../model";
import { element } from "../plate-check";

export const path = "/api/printers/atlas/plate-check";
export const post = `POST ${path}`;
export const admin: Session = { epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } };
export const empty: Calibration = {
  name: "Atlas",
  revision: "first",
  area: null,
  references: [],
  trigger: null,
  pre_print_enabled: false,
};
export const preview = { image: "data:image/jpeg;base64,/9j/2Q==", token: "photo" };
export const day = { id: "day", name: "Daylight", image: "data:image/jpeg;base64,/9j/4A==" };
export const light = { id: "lit", name: "Enclosure light", image: "data:image/jpeg;base64,/9j/4Q==" };
export const calibrated: Calibration = {
  name: "Atlas",
  revision: "second",
  area: [
    [0.25, 0.25],
    [0.75, 0.25],
    [0.9, 0.9],
    [0.1, 0.9],
  ],
  references: [day, light],
  trigger: null,
  pre_print_enabled: false,
};
export const result: Result = {
  image: "data:image/jpeg;base64,/9j/2w==",
  verdict: "change",
  reference_id: light.id,
  ratio: 0.171,
  marks: [4202, 4203, 4363],
};

type Route = (init: RequestInit) => Response | Promise<Response>;
const fixtures = new Set<{ readonly frame: HTMLIFrameElement; readonly runtime: BrowserRuntime }>();
export const status = (code: number) => new Response(null, { status: code });

afterEach(() => {
  for (const { frame, runtime } of fixtures) {
    frame.contentDocument?.body.replaceChildren();
    runtime.setSession(null);
    frame.remove();
  }
  fixtures.clear();
});

function documentFixture() {
  const frame = document.createElement("iframe");
  // A fresh about:blank document gives each mount its own real runtime and custom element registry.
  const settings = Reflect.get(window, "happyDOM").settings;
  const previous = settings.enableIframePageLoading;
  settings.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    settings.enableIframePageLoading = previous;
  }
  const doc = frame.contentDocument;
  const view = frame.contentWindow;
  if (!doc || !view) throw new Error("Could not open the fixture document");
  return { frame, doc, view };
}

export function mount(initial: Readonly<Record<string, Route>> = {}, ingressPath = "") {
  const { frame, doc, view } = documentFixture();
  const routes = new Map(Object.entries(initial));
  const traffic: { target: string; body: unknown; signal: AbortSignal | null | undefined }[] = [];
  const runtime = installRuntime(doc, {
    installed: [{ id: "printers", apiBase: "/api/printers/" }],
    ingressPath,
    fetch: async (url, init) => {
      const target = `${init.method ?? "GET"} ${url}`;
      const body: unknown = typeof init.body === "string" ? JSON.parse(init.body) : undefined;
      traffic.push({ target, body, signal: init.signal });
      return routes.get(target)?.(init) ?? status(404);
    },
  });
  runtime.setSession(admin);
  fixtures.add({ runtime, frame });

  view.customElements.define("printers-plate-check", element);
  const check = doc.createElement("printers-plate-check");
  if (!(check instanceof element)) throw new Error("Fixture did not construct printers-plate-check");
  check.setAttribute("printer-id", "atlas");
  doc.body.append(check);
  const ui = within(check);
  const button = (name: string) => ui.getByRole<HTMLButtonElement>("button", { name });
  const nameField = () => ui.getByRole<HTMLInputElement>("textbox", { name: "Reference name" });
  const confirm = () => ui.getByRole<HTMLInputElement>("checkbox", { name: "I inspected the plate and it is empty." });
  return {
    check,
    doc,
    view,
    runtime,
    traffic,
    ui,
    button,
    nameField,
    confirm,
    route: (target: string, handler: Route) => routes.set(target, handler),
    reply: (target: string, body: unknown) => routes.set(target, () => Response.json(body)),
    save(body: Calibration) {
      routes.set(post, () => {
        routes.set(`GET ${path}`, () => Response.json(body));
        return Response.json(body);
      });
    },
    sent: (target: string) => traffic.filter((call) => call.target === target).map(({ body }) => body),
    async click(name: string) {
      const target = button(name);
      if (!target.disabled) fireEvent.click(target);
      await check.updateComplete;
    },
    async setName(name: string) {
      fireEvent.input(nameField(), { target: { value: name } });
      await check.updateComplete;
    },
    async inspect() {
      fireEvent.click(confirm());
      await check.updateComplete;
    },
    async arrow(corner: number, key: string, count = 1) {
      const target = button(`Corner ${corner}`);
      target.focus();
      for (let index = 0; index < count; index += 1) {
        fireEvent.keyDown(target, { key });
        await check.updateComplete;
      }
    },
    async actionStatus(action: string) {
      await waitFor(() => expect(ui.getByRole("status").getAttribute("data-action")).toBe(action));
    },
  };
}

export async function visit(body = calibrated) {
  const mounted = mount({ [`GET ${path}`]: () => Response.json(body) });
  await mounted.ui.findByRole("button", { name: "Calibration" });
  return mounted;
}
