import { afterEach } from "bun:test";
import { type BrowserRuntime, installRuntime, type Session } from "@prism3d/shared/runtime";
import { fireEvent, within } from "@testing-library/dom";
import type { PrusaPrinter } from "../../../fleet-data/prusa-fleet";
import type { Mode } from "../binding";
import { element } from "../prusa";

export const target = {
  id: "52038799-aa3a-45ca-ad08-125850ea35a2",
  account_id: "e025628b-35c3-48f5-aaf4-e13c8f2c9f7e",
  revision: "d3298caf-16ca-46af-9776-84d5e4e59dcd",
};

export const printer: PrusaPrinter = {
  ...target,
  name: "Studio Core",
  location: "Loft",
  model: "COREONE",
  connection: "Studio account",
  online: true,
  state: "IDLE",
  checked_at: "2026-11-25T18:00:00Z",
  cloud_snapshots: true,
  can_manage_camera: true,
};

export const linked: PrusaPrinter = {
  ...printer,
  local_id: "4551948d-99a1-401f-8ace-98fc53279ff9",
  local_revision: "4d5044e6-6358-4c53-a5a5-e9e14877f11f",
};

export const member: Session = {
  epoch: 1,
  access: { role: "member", profile: "fixture", version: 0, printer_ids: [] },
};
const admin: Session = { epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } };
const documents = new Set<{ frame: HTMLIFrameElement; runtime: BrowserRuntime }>();
afterEach(() => {
  for (const { frame, runtime } of documents) {
    frame.contentDocument?.body.replaceChildren();
    runtime.setSession(null);
    frame.remove();
  }
  documents.clear();
});

function documentFor(tag: string) {
  const frame = document.createElement("iframe");
  // Allow only the fixture's about:blank frame while keeping API traffic on the fake below.
  const settings = Reflect.get(window, "happyDOM").settings;
  const previous = settings.enableIframePageLoading;
  settings.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    settings.enableIframePageLoading = previous;
  }
  const doc = frame.contentDocument;
  const windowForFrame = frame.contentWindow;
  if (!doc || !windowForFrame) throw new Error("Could not open the private fixture document");
  windowForFrame.customElements.define(tag, element);
  return { frame, doc, windowForFrame };
}

interface Call {
  readonly path: string;
  readonly init: RequestInit;
  readonly body: unknown;
}

export const api = "/ingress/fixture/api/printers/prusa-connect";
export const status = (code: number) => new Response(null, { status: code });
export const settle = () => new Promise<void>((resolve) => setImmediate(resolve));

export function fixture(answer: (call: Call) => Response | Promise<Response> = () => status(204), session = admin) {
  const tag = "printers-prusa";
  const { frame, doc, windowForFrame } = documentFor(tag);
  const calls: Call[] = [];
  const runtime = installRuntime(doc, {
    installed: [{ id: "printers", apiBase: "/api/printers/" }],
    ingressPath: "/ingress/fixture",
    fetch: (path, init) => {
      const body: unknown = typeof init.body === "string" ? JSON.parse(init.body) : undefined;
      const call = { path, init, body };
      calls.push(call);
      return Promise.resolve(answer(call));
    },
    openChanges: () => {
      throw new Error("Private data must not open a change stream");
    },
  });
  runtime.setSession(session);
  documents.add({ frame, runtime });
  return {
    calls,
    runtime,
    doc,
    window: windowForFrame,
    mount(mode: Mode, snapshot = printer) {
      const view = doc.createElement(tag);
      if (!(view instanceof element)) throw new Error("Fixture could not mount the actual private element");
      view.mode = mode;
      view.snapshot = snapshot;
      doc.body.append(view);
      const screen = within(view);
      return {
        view,
        screen,
        async click(name: string) {
          fireEvent.click(await screen.findByRole("button", { name }));
        },
      };
    },
  };
}
