import { type BrowserRuntime, type FetchApi, installRuntime, type Session } from "@prism3d/shared/runtime";
import { within } from "@testing-library/dom";
import type { Camera, Printer } from "../../../fleet-data/printers";
import { element } from "../camera";

export const mjpeg: Camera = { kind: "mjpeg", shown: "Fixture camera" };
export const session: Session = { epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } };

export function printer(overrides: Partial<Printer> = {}): Printer {
  return {
    id: "atlas",
    name: "Atlas",
    address: "http://printer.invalid",
    status: "connected",
    job_state: "standby",
    job_name: "",
    job_progress: 0,
    nozzle_temp: null,
    bed_temp: null,
    model: { id: "fixture", name: "Fixture", description: "", protocol: "moonraker", drawing: "single" },
    toolheads: [],
    chamber_temp: null,
    print_duration: null,
    remaining_seconds: null,
    slots: null,
    light_on: null,
    has_token: false,
    camera: mjpeg,
    ...overrides,
  };
}

const fixtures = new Set<{ frame: HTMLIFrameElement; runtime: BrowserRuntime; camera: element; restore: () => void }>();
export async function cleanCameras() {
  for (const { frame, runtime, restore, camera } of fixtures) {
    camera.remove();
    runtime.setSession(null);
    // Disconnection can schedule a final paint. Keep its Lit markers alive until it settles.
    await camera.updateComplete;
    frame.remove();
    restore();
  }
  fixtures.clear();
}

function happyDom(view: Window): { setViewport: (size: { width?: number; height?: number }) => void } {
  const controls: unknown = Reflect.get(view, "happyDOM");
  if (
    typeof controls !== "object" ||
    controls === null ||
    !("setViewport" in controls) ||
    typeof controls.setViewport !== "function"
  ) {
    throw new Error("Expected Happy DOM viewport controls");
  }
  const set = controls.setViewport;
  return { setViewport: (size) => set.call(controls, size) };
}

function localFrame() {
  const frame = document.createElement("iframe");
  // Only this about:blank document is opened; external iframe loading stays disabled.
  const browser: unknown = Reflect.get(window, "happyDOM");
  const settings = typeof browser === "object" && browser && "settings" in browser ? browser.settings : undefined;
  if (typeof settings !== "object" || !settings || !("enableIframePageLoading" in settings)) {
    throw new Error("Expected Happy DOM settings");
  }
  const previous = settings.enableIframePageLoading;
  settings.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    settings.enableIframePageLoading = previous;
  }
  return frame;
}

interface Options {
  readonly setup?: (camera: element) => void;
  readonly fetch?: FetchApi;
  readonly viewport?: { width?: number; height?: number };
}

export function mount({ setup, fetch = async () => new Response(null, { status: 404 }), viewport }: Options = {}) {
  const frame = localFrame();
  const doc = frame.contentDocument;
  const view = frame.contentWindow;
  if (!doc || !view) throw new Error("Expected a local fixture document");
  const base = doc.createElement("base");
  base.href = document.baseURI;
  doc.head.append(base);
  const runtime = installRuntime(doc, {
    installed: [{ id: "printers", apiBase: "/api/printers/" }],
    ingressPath: "/ingress",
    fetch,
  });
  const resizePage = happyDom(window).setViewport;
  const setViewport: typeof resizePage = (viewport) => {
    resizePage(viewport);
    // The shared test viewport sends resize to its main window only.
    view.dispatchEvent(new Event("resize"));
  };
  const originalSize = { width: window.innerWidth, height: window.innerHeight };
  setViewport(viewport ?? { width: 1200, height: 800 });
  runtime.setSession(session);
  view.customElements.define("printers-camera", element);
  const camera = doc.createElement("printers-camera");
  if (!(camera instanceof element)) throw new Error("Expected a camera element");
  fixtures.add({ runtime, frame, camera, restore: () => setViewport(originalSize) });
  camera.printer = printer();
  setup?.(camera);
  doc.body.append(camera);
  return { camera, screen: within(camera), doc, runtime, setViewport };
}

export const tick = () => new Promise<void>((resolve) => setImmediate(resolve));
