// A stand-in for the Prism3D API in component tests. Routes answer by method and path; every
// request is recorded so a test can check what the screen sent. Anything unrouted is a 404. A route
// may answer later, by returning a promise.

/** `query` is the search string, such as "?range=day", or "" when there is none. */
export type Sent = { method: string; path: string; body: unknown; query: string; headers: Headers };
type Reply = { status?: number; body?: unknown; headers?: HeadersInit };
type Route = Reply | ((sent: Sent, init?: RequestInit) => Reply | Promise<Reply>);

const realFetch = globalThis.fetch;

/** Fails when `signal` aborts, with its reason, as the browser's fetch does. */
function stopped(signal: AbortSignal): Promise<never> {
  return new Promise((_, reject) => signal.addEventListener("abort", () => reject(signal.reason), { once: true }));
}

/**
 * The browser's side of a Server-Sent Events stream, which the test opens, sends events on and
 * drops. Installed only when a test asks for the change stream, so other tests run without one.
 */
class FakeEventSource extends EventTarget {
  static opened: FakeEventSource[] = [];
  readonly url: string;
  closed = false;

  constructor(url: string) {
    super();
    this.url = url;
    FakeEventSource.opened.push(this);
  }

  close() {
    this.closed = true;
  }
}

/** The streams the page has open now. */
const openStreams = () => FakeEventSource.opened.filter((source) => !source.closed);

function emit(type: string, data?: unknown) {
  for (const source of openStreams()) {
    source.dispatchEvent(data === undefined ? new Event(type) : new MessageEvent(type, { data: JSON.stringify(data) }));
  }
}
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
    const body = typeof init?.body === "string" ? JSON.parse(init.body) : init?.body;
    const request = { method, path: url.pathname, body, query: url.search, headers: new Headers(init?.headers) };
    sent.push(request);
    const route = routes.get(`${method} ${url.pathname}`);
    const answer = typeof route === "function" ? route(request, init) : (route ?? { status: 404 });
    // As in the browser, a read the page stops fails at once, however long its answer takes.
    const signal = init?.signal;
    signal?.throwIfAborted();
    const reply = await (signal ? Promise.race([answer, stopped(signal)]) : answer);
    const status = reply.status ?? 200;
    const content = reply.body instanceof Blob ? reply.body : JSON.stringify(reply.body);
    return new Response(status === 204 ? null : content, {
      status,
      ...(reply.headers === undefined ? {} : { headers: reply.headers }),
    });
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
    /** Gives the page a change stream at `path`, which the test opens, sends on and drops. */
    stream(path: string) {
      (globalThis as { EventSource?: unknown }).EventSource = FakeEventSource;
      return {
        opened: () => openStreams().filter((source) => source.url === path).length,
        open: () => emit("open"),
        send: (kind: string, data: unknown) => emit(kind, data),
        drop: () => emit("error"),
      };
    },
  };
}

export function resetFakeApi() {
  globalThis.fetch = realFetch;
  delete (globalThis as { EventSource?: unknown }).EventSource;
  FakeEventSource.opened = [];
  routes = new Map();
  sent = [];
  navigations = [];
}
