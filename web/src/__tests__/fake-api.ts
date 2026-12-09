// A stand-in for the Prism3D API in component tests. Routes answer by method and path; every
// request is recorded so a test can check what the screen sent. Anything unrouted is a 404. A route
// may answer later, by returning a promise.

/** `query` is the search string, such as "?range=day", or "" when there is none. */
export type Sent = { method: string; path: string; body: unknown; query: string };
type Reply = { status?: number; body?: unknown };
type Route = Reply | ((sent: Sent) => Reply | Promise<Reply>);

const realFetch = globalThis.fetch;
let routes = new Map<string, Route>();
let sent: Sent[] = [];
let navigations: string[] = [];

/** Installs the fake. `routes` maps "GET /api/printers" to a reply or a function of the request. */
export function fakeApi(initial: Record<string, Route> = {}) {
  routes = new Map(Object.entries(initial));
  sent = [];
  navigations = [];
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), window.location.origin);
    const method = (init?.method ?? "GET").toUpperCase();
    const body = typeof init?.body === "string" ? JSON.parse(init.body) : undefined;
    const request = { method, path: url.pathname, body, query: url.search };
    sent.push(request);
    const route = routes.get(`${method} ${url.pathname}`);
    const reply = await (typeof route === "function" ? route(request) : (route ?? { status: 404 }));
    const status = reply.status ?? 200;
    const text = reply.body === undefined ? null : JSON.stringify(reply.body);
    return new Response(status === 204 ? null : text, { status });
  }) as typeof fetch;
  window.location.assign = ((path: string | URL) => {
    navigations.push(String(path));
  }) as typeof window.location.assign;
  return {
    route(key: string, route: Route) {
      routes.set(key, route);
    },
    sent: (method: string, path: string) =>
      sent.filter((request) => request.method === method && request.path === path),
    navigations: () => navigations,
  };
}

export function resetFakeApi() {
  globalThis.fetch = realFetch;
  routes = new Map();
  sent = [];
  navigations = [];
}
