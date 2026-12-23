import { type BrowserRuntime, type FetchApi, installRuntime, type Session } from "@prism3d/shared/runtime";
import { fireEvent, within } from "@testing-library/dom";
import { LitElement } from "lit";
import manifest from "../../../../manifest.json";
import type { FleetPrinter } from "../../../fleet-data/fleet-printer";
import { element } from "../card";

const ADMIN: Session = { epoch: 1, access: { role: "admin", profile: "fixture", version: 0 } };
export function member(printers: readonly string[] | null): Session {
  return {
    epoch: 1,
    access: { role: "member", profile: "fixture", version: 0, printer_ids: printers ? [...printers] : null },
  };
}

const frames = new Map<HTMLIFrameElement, BrowserRuntime>();
export async function cleanCardFixtures() {
  for (const [frame, runtime] of frames) {
    const body = frame.contentDocument?.body;
    const elements = Array.from(body?.querySelectorAll("*") ?? []).filter((node): node is LitElement => node instanceof LitElement);
    body?.replaceChildren();
    runtime.setSession(null);
    await Promise.all(elements.map((node) => node.updateComplete));
    frame.remove();
  }
  frames.clear();
}

function page() {
  const frame = document.createElement("iframe");
  // The harness permits only this local about:blank document, not an external application.
  const settings = Reflect.get(window, "happyDOM").settings;
  const previous = settings.enableIframePageLoading;
  settings.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    settings.enableIframePageLoading = previous;
  }
  if (!frame.contentDocument || !frame.contentWindow) throw new Error("Missing card test document");
  const base = frame.contentDocument.createElement("base");
  base.href = document.baseURI;
  frame.contentDocument.head.append(base);
  return { frame, doc: frame.contentDocument, registry: frame.contentWindow.customElements };
}

function entry(value: unknown): value is { element: CustomElementConstructor } {
  return (
    typeof value === "object" &&
    value !== null &&
    "element" in value &&
    typeof value.element === "function" &&
    value.element.prototype instanceof HTMLElement
  );
}

/** Resolve the real manifest publications, even when children are loaded after a disclosure. */
function publicationLoader(doc: Document, registry: CustomElementRegistry) {
  const allowed = new Set(manifest.elements.map(({ tag }) => tag));
  const entries = new Map<string, Promise<void>>();
  return async (owner: string, tag: string) => {
    if (owner !== manifest.id || !allowed.has(tag)) throw new Error(`Unexpected publication: ${owner}/${tag}`);
    let registration = entries.get(tag);
    if (!registration) {
      const name = tag.slice(owner.length + 1);
      registration = import(new URL(`../../${name}/${name}.ts`, import.meta.url).href).then((value: unknown) => {
        if (!entry(value)) throw new Error(`Missing entry for ${tag}`);
        registry.define(tag, value.element);
      });
      entries.set(tag, registration);
    }
    await registration;
    return doc.createElement(tag);
  };
}

export const API = "/ingress/test/api/printers";
export const settle = () => new Promise<void>((resolve) => setImmediate(resolve));
export const status = (code: number) => new Response(null, { status: code });
type Card = InstanceType<typeof element>;
type Input = Partial<
  Pick<Card, "link" | "cloudAvailable" | "layout" | "mode" | "expanded" | "cameraOpen" | "playback">
>;

export function mount(printer: FleetPrinter, input: Input = {}, session = ADMIN, answer?: FetchApi) {
  const { frame, doc, registry } = page();
  const requests: { url: string; method: string; body: unknown }[] = [];
  const runtime = installRuntime(doc, {
    installed: [{ id: "printers", apiBase: "/api/printers/" }],
    ingressPath: "/ingress/test",
    placeElement: publicationLoader(doc, registry),
    fetch: (url, init) => {
      const body: unknown = typeof init.body === "string" ? JSON.parse(init.body) : null;
      requests.push({ url, method: init.method ?? "GET", body });
      return answer?.(url, init) ?? Promise.resolve(status(404));
    },
    openChanges: () => Object.assign(new EventTarget(), { close() {} }),
  });
  frames.set(frame, runtime);
  runtime.setSession(session);
  registry.define("printers-card", element);
  const card = doc.createElement("printers-card");
  if (!(card instanceof element)) throw new Error("Missing registered card");
  card.printer = printer;
  Object.assign(card, input);
  doc.body.append(card);
  const screen = within(card);
  return {
    card,
    doc,
    requests,
    screen,
    async click(name: string | RegExp) {
      const button = await screen.findByRole<HTMLButtonElement>("button", { name });
      button.focus();
      fireEvent.click(button);
      return button;
    },
    observe(type: string) {
      const events: unknown[] = [];
      card.addEventListener(type, (event) => {
        if (event instanceof CustomEvent) events.push(event.detail);
      });
      return events;
    },
  };
}
