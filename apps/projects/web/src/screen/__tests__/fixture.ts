import { afterEach } from "bun:test";
import { BrowserRuntime, type RuntimeOptions, type Session } from "@prism3d/shared/runtime";

export const member: Session = {
  epoch: 1,
  access: { profile: "ada", version: 1, printer_ids: null, role: "member" },
};

export type Sent = { method: string; path: string; body: unknown; query: string; headers: Headers };
type Reply = { status?: number; body?: unknown; headers?: HeadersInit };
type Route = Reply | ((sent: Sent, init: RequestInit) => Reply | Promise<Reply>);
type Options = {
  path?: string;
  session?: Session | null;
  ingressPath?: string;
  installed?: boolean;
  placeElement?: RuntimeOptions["placeElement"];
};

const runtimes = new Set<BrowserRuntime>();
const assign = window.location.assign;

afterEach(() => {
  document.body.replaceChildren();
  window.history.replaceState(null, "", "/");
  window.location.assign = assign;
  delete document.documentElement.dataset["ingressPath"];
  delete document.documentElement.dataset["filamentHost"];
  for (const runtime of runtimes) runtime.setSession(null);
  runtimes.clear();
});

function beforeAbort<T>(answer: T | Promise<T>, signal: AbortSignal | null | undefined) {
  if (!signal) return Promise.resolve(answer);
  signal.throwIfAborted();
  return new Promise<T>((resolve, reject) => {
    const abort = () => reject(signal.reason);
    signal.addEventListener("abort", abort, { once: true });
    void Promise.resolve(answer)
      .then(resolve, reject)
      .finally(() => signal.removeEventListener("abort", abort));
  });
}

function response(reply: Reply) {
  const status = reply.status ?? 200;
  const content = reply.body instanceof Blob ? reply.body : JSON.stringify(reply.body);
  return new Response(status === 204 ? null : content, { status, headers: reply.headers ?? {} });
}

export function projectsFixture(
  initial: Record<string, Route> = {},
  { path = "/library", session = member, ingressPath = "", installed = true, placeElement }: Options = {},
) {
  if (ingressPath) {
    document.documentElement.dataset["filamentHost"] = "home-assistant";
    document.documentElement.dataset["ingressPath"] = ingressPath;
  }
  window.history.replaceState(null, "", ingressPath + path);
  const routes = new Map(Object.entries(initial));
  const requests: Sent[] = [];
  const navigations: string[] = [];
  window.location.assign = (url) => {
    navigations.push(String(url));
  };
  const runtime = new BrowserRuntime({
    installed: installed ? [{ id: "projects", apiBase: "/api/projects/" }] : [],
    ingressPath,
    ...(placeElement ? { placeElement } : {}),
    async fetch(address, init) {
      const url = new URL(address, document.location.origin);
      const method = init.method ?? "GET";
      const body = typeof init.body === "string" ? JSON.parse(init.body) : init.body;
      const sent = { method, path: url.pathname, query: url.search, headers: new Headers(init.headers), body };
      requests.push(sent);
      const handler = routes.get(`${method} ${url.pathname}`);
      const answer = typeof handler === "function" ? handler(sent, init) : (handler ?? { status: 404 });
      return response(await beforeAbort(answer, init.signal));
    },
  });
  runtimes.add(runtime);
  runtime.setSession(session);
  return {
    runtime,
    route: (key: string, reply: Route) => routes.set(key, reply),
    sent: (method: string, path: string) =>
      requests.filter((request) => request.method === method && request.path === path),
    requests,
    navigations,
    mount<T extends HTMLElement>(tag: string, ctor: new () => T, props: Partial<T> = {}) {
      if (!customElements.get(tag)) customElements.define(tag, ctor);
      const node = document.createElement(tag) as T;
      Object.assign(node, { runtime }, props);
      document.body.append(node);
      return node;
    },
  };
}
