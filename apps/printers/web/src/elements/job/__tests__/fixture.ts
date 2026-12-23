import { type BrowserRuntime, type FetchApi, installRuntime, type Session } from "@prism3d/shared/runtime";
import { fireEvent, within } from "@testing-library/dom";
import type { Printer, PrinterModel } from "../../../fleet-data/printers";
import { element } from "../job";

const model: PrinterModel = {
  id: "snapmaker-u1",
  name: "Snapmaker U1",
  description: "Enclosed four-toolhead",
  protocol: "moonraker",
  drawing: "toolchanger",
};

export const x1c: PrinterModel = {
  id: "bambu-x1c",
  name: "Bambu Lab X1 Carbon",
  description: "Enclosed CoreXY",
  protocol: "bambu",
  drawing: "enclosed",
};

export function printer(overrides: Partial<Printer> = {}): Printer {
  return {
    id: "7",
    name: "Bench One",
    address: "http://printer.invalid",
    status: "connected",
    job_state: "standby",
    job_name: "Bracket",
    job_progress: 0,
    nozzle_temp: null,
    bed_temp: null,
    model,
    toolheads: [],
    chamber_temp: null,
    print_duration: null,
    remaining_seconds: null,
    slots: null,
    light_on: null,
    has_token: false,
    ...overrides,
  };
}

export const admin = { epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } } as const;
type Route = (init: RequestInit) => Response | Promise<Response>;
type Options = {
  routes?: Record<string, Route>;
  canOperate?: boolean;
  session?: Session;
  ingressPath?: string;
};
const scopes: { frame: HTMLIFrameElement; runtime: BrowserRuntime; printerId: Printer["id"] }[] = [];

export function cleanup() {
  for (const { frame, runtime, printerId } of scopes.splice(0)) {
    frame.contentDocument?.body.replaceChildren();
    runtime.setSession(null);
    frame.remove();
    sessionStorage.removeItem(`prism3d:recovery:${printerId}`);
  }
}

function fixtureFrame() {
  const frame = document.createElement("iframe");
  // Let the DOM harness create a fresh local document with its own installed runtime.
  const browser = Reflect.get(window, "happyDOM").settings;
  const previous = browser.enableIframePageLoading;
  browser.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    browser.enableIframePageLoading = previous;
  }
  return frame;
}

export async function mount(shown: Printer, options: Options = {}) {
  const frame = fixtureFrame();
  const doc = frame.contentDocument;
  if (!doc || !frame.contentWindow) throw new Error("Could not open a fixture document");
  const requests: { target: string; body: unknown }[] = [];
  const fetch: FetchApi = async (url, init) => {
    const target = `${init.method ?? "GET"} ${url}`;
    requests.push({ target, body: typeof init.body === "string" ? JSON.parse(init.body) : null });
    return options.routes?.[target]?.(init) ?? new Response(null, { status: 404 });
  };
  const runtime = installRuntime(doc, {
    installed: [{ id: "printers", apiBase: "/api/printers/" }],
    ingressPath: options.ingressPath ?? "",
    fetch,
  });
  scopes.push({ frame, runtime, printerId: shown.id });
  runtime.setSession(options.session ?? admin);
  frame.contentWindow.customElements.define("printers-job", element);
  const job = doc.createElement("printers-job");
  if (!(job instanceof element)) throw new Error("Fixture did not construct printers-job");
  job.printer = shown;
  job.canOperate = options.canOperate ?? true;
  doc.body.append(job);
  await job.updateComplete;
  const screen = within(job);
  return {
    job,
    screen,
    runtime,
    doc,
    requests,
    summary: within(screen.getByRole("region", { name: "Job" })),
    update: async (next: Printer) => {
      job.printer = next;
      await job.updateComplete;
    },
    click: async (name: string, parent = screen) => {
      fireEvent.click(await parent.findByRole("button", { name }));
      await job.updateComplete;
    },
  };
}

export function deferred<T>() {
  let resolve: (answer: T) => void = () => {};
  const promise = new Promise<T>((complete) => {
    resolve = complete;
  });
  return { promise, resolve };
}
