import { afterEach } from "bun:test";
import { type BrowserRuntime, installRuntime, type RuntimeOptions, type Session } from "@prism3d/shared/runtime";
import { waitFor, within } from "@testing-library/dom";
import { element } from "../history";
import type { History } from "../history-data";

class TestStream extends EventTarget {
  closed = false;
  constructor(readonly url: string) {
    super();
  }
  close() {
    this.closed = true;
  }
  notice(ids: readonly string[]) {
    this.dispatchEvent(new MessageEvent("sampled", { data: JSON.stringify({ ids }) }));
  }
}

const documents = new Set<{ runtime: BrowserRuntime; frame: HTMLIFrameElement }>();
afterEach(() => {
  for (const { runtime, frame } of documents) {
    frame.contentDocument?.body.replaceChildren();
    runtime.setSession(null);
    frame.remove();
  }
  documents.clear();
});

function testDocument() {
  const frame = document.createElement("iframe");
  // Temporarily allow Happy DOM to open only the fixture's local about:blank document.
  const settings = Reflect.get(window, "happyDOM").settings;
  const before = settings.enableIframePageLoading;
  settings.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    settings.enableIframePageLoading = before;
  }
  const doc = frame.contentDocument;
  const frameWindow = frame.contentWindow;
  if (!doc || !frameWindow) throw new Error("Could not open the isolated fixture document");
  frameWindow.customElements.define("printers-history", element);
  return { doc, frame };
}

export const SESSION: Session = { epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } };

export function fixture(
  answer: (request: URL, init: RequestInit) => Response | Promise<Response> = () => historyReply(),
  options?: Partial<Pick<RuntimeOptions, "ingressPath" | "installed">>,
) {
  const { doc, frame } = testDocument();
  const streams: TestStream[] = [];
  const runtime = installRuntime(doc, {
    installed: [{ id: "printers", apiBase: "/api/printers/" }],
    openChanges: (url) => {
      const stream = new TestStream(url);
      streams.push(stream);
      return stream;
    },
    fetch: (url, init) => Promise.resolve(answer(new URL(url, "https://fixture.invalid"), init)),
    ...options,
  });
  documents.add({ runtime, frame });
  runtime.setSession(SESSION);
  return {
    doc,
    runtime,
    stream() {
      const source = streams.at(-1);
      if (!source) throw new Error("Printers did not open a change stream");
      return source;
    },
    mount({ printerId = "1", series = "bed", name = "Bed", unit = "°" } = {}) {
      const panel = doc.createElement("printers-history");
      if (!(panel instanceof element)) throw new Error("Fixture did not mount the published element");
      panel.setAttribute("printer-id", printerId);
      panel.setAttribute("series", series);
      panel.setAttribute("name", name);
      panel.setAttribute("unit", unit);
      doc.body.append(panel);
      const screen = within(panel);
      const state = () => screen.getByRole("region", { name: "History" }).getAttribute("data-history-state");
      return {
        panel,
        screen,
        state,
        waitForState: (expected: string) =>
          waitFor(
            () => {
              if (state() !== expected) throw new Error(`Expected history state ${expected}, got ${state()}`);
            },
            { container: panel },
          ),
        stats: () => screen.getAllByRole("definition").map((value) => value.textContent?.trim()),
      };
    },
  };
}

/** The bed over a print's first five minutes: heating to 60°. */
export function history(overrides: Partial<History> = {}): History {
  const from = 1_700_000_000;
  return {
    from,
    to: from + 300,
    job_started: from,
    points: [
      { at: from, value: 25, target: 60 },
      { at: from + 100, value: 45, target: 60 },
      { at: from + 200, value: 59.6, target: 60 },
      { at: from + 300, value: 60.1, target: 60 },
    ],
    stats: { now: 60.1, avg: 47.4, min: 25, max: 60.1 },
    ...overrides,
  };
}

export const historyReply = (overrides?: Partial<History>) => Response.json(history(overrides));
export const status = (code: number) => new Response(null, { status: code });
export const tally = (now: number) => ({ now, avg: now, min: now, max: now });
export const settle = () => new Promise<void>((resolve) => setImmediate(resolve));
