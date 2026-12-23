import { type BrowserContext, expect, type Request, type Route } from "@playwright/test";
import type { Access } from "../../../shared/web/src/runtime/session";
import { polyterra } from "../../../web/src/filament/__tests__/fixtures";
import type { Shelf } from "../../../web/src/filament/data/spools";

const viewer: Access = { role: "member", profile: "filament-browser", version: 1, printer_ids: null };

export const emptyStock: Shelf = {
  attribution: null,
  counts: { spools: 0, in_printers: 0, drying: 0, running_low: 0, used_up: 0, on_order: 0 },
  groups: [],
};

type Handler = (route: Route, request: Request, url: URL) => Promise<void>;
type Answers = Readonly<Record<string, Handler>>;

export function json(body: unknown, status = 200): Handler {
  return (route) => route.fulfill({ status, json: body });
}

/** Keep the private screen API fixture local to this suite; unknown calls are test failures. */
export async function fixture(context: BrowserContext, answers: Answers, access: Access = viewer) {
  const routes: Answers = {
    "GET /api/session/permissions": json(access),
    // These tests are not change-stream tests. HTTP 204 tells native EventSource not to reconnect.
    "GET /api/filament/events": (route) => route.fulfill({ status: 204 }),
    "GET /api/filament/spools/used-up": json({ spools: [] }),
    "GET /api/filament/spools/on-order": json({ spools: [] }),
    "GET /api/filament/spools/links": json([]),
    "GET /api/filament/catalog/filaments/polymaker-polyterra-pla": json(polyterra),
    "GET /api/filament/place-climate": json({ bindings: [] }),
    "GET /api/filament/reusable-spools": json({ reusable_spools: [] }),
    ...answers,
  };
  await context.route("**/api/**", async (route, request) => {
    const url = new URL(request.url());
    const key = `${request.method()} ${url.pathname}`;
    const answer = routes[key];
    if (answer) return answer(route, request, url);
    // Tests check link selection and focus, not the renderer's output.
    if (request.method() === "GET" && /^\/api\/filament\/labels\/.+\.png$/.test(url.pathname)) {
      return route.fulfill({
        contentType: "image/svg+xml",
        body: '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>',
      });
    }
    await route.abort();
    throw new Error(`Unexpected Filament fixture request: ${key}`);
  });
}

/** Checks only the named input fields; the fixture never computes its response from the input. */
export function expectBody(request: Request, fields: Readonly<Record<string, unknown>>) {
  const body: unknown = request.postDataJSON();
  expect(body).toMatchObject(fields);
}
