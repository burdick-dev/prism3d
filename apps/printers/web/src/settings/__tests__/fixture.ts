import { afterEach } from "bun:test";
import { type BrowserRuntime, installRuntime } from "@prism3d/shared/runtime";
import { within } from "@testing-library/dom";
import type { SectionContext } from "../../../../../../shared/web/src/settings";

type Route = (init: RequestInit) => Response | Promise<Response>;
type Call = { target: string; body: unknown };
class TestStream extends EventTarget {
  closed = false;

  constructor(readonly url: string) {
    super();
  }

  close() {
    this.closed = true;
  }
}

const sessions = new Set<{ runtime: BrowserRuntime; frame: HTMLIFrameElement }>();

afterEach(() => {
  for (const { runtime, frame } of sessions) {
    frame.contentDocument?.body.replaceChildren();
    runtime.setSession(null);
    frame.remove();
  }
  sessions.clear();
});

export const admin = { epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } } as const;
export const member = {
  epoch: 1,
  access: { role: "member", profile: "fixture", version: 0, printer_ids: null },
} as const;
export const status = (code: number) => new Response(null, { status: code });
export const settle = () => new Promise<void>((resolve) => setImmediate(resolve));

export function fixture<T extends HTMLElement & { settings: SectionContext | undefined }>(
  tag: string,
  Element: new () => T,
  initial: Record<string, Route>,
  input: Partial<SectionContext> = {},
) {
  const frame = document.createElement("iframe");
  // The Happy DOM preload disables all iframe loading by default. Temporarily allow only this local about:blank.
  const browser = Reflect.get(window, "happyDOM").settings;
  const previous = browser.enableIframePageLoading;
  browser.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    browser.enableIframePageLoading = previous;
  }
  const doc = frame.contentDocument;
  const windowForFrame = frame.contentWindow;
  if (!doc || !windowForFrame) throw new Error("Could not open the isolated fixture document");
  const routes = new Map(Object.entries(initial));
  const calls: Call[] = [];
  const navigations: string[] = [];
  const availability: boolean[] = [];
  const streams: TestStream[] = [];
  const runtime = installRuntime(doc, {
    installed: [
      { id: "host", apiBase: "/api/" },
      { id: "printers", apiBase: "/api/printers/" },
    ],
    ingressPath: input.ingressPath ?? "",
    openChanges: (url) => {
      const stream = new TestStream(url);
      streams.push(stream);
      return stream;
    },
    fetch: async (url, init) => {
      const target = `${init.method ?? "GET"} ${url}`;
      const body = typeof init.body === "string" ? JSON.parse(init.body) : undefined;
      calls.push({ target, body });
      return routes.get(target)?.(init) ?? status(404);
    },
  });
  const settings: SectionContext = {
    session: admin,
    installed: [{ id: "printers", settingsSections: [] }],
    visible: true,
    ingressPath: "",
    standaloneFilament: false,
    climate: false,
    invoiceAi: false,
    policy: "required",
    returnUrl: new URL("https://fixture.invalid/settings?category=printers"),
    reportAvailable: (value) => availability.push(value),
    reportPolicy: () => {},
    navigate: (href) => navigations.push(href),
    ...input,
  };
  runtime.setSession(settings.session);
  sessions.add({ runtime, frame });
  windowForFrame.customElements.define(tag, Element);
  const element = doc.createElement(tag);
  if (!(element instanceof Element)) throw new Error("Fixture did not construct the requested element");
  element.settings = settings;
  doc.body.append(element);
  return {
    runtime,
    settings,
    calls,
    navigations,
    availability,
    streams,
    element,
    document: doc,
    screen: within(element),
    route: (target: string, handler: Route) => routes.set(target, handler),
    sent: (target: string) => calls.filter((call) => call.target === target).map(({ body }) => body),
  };
}
