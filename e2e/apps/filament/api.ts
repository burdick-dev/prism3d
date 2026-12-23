import { type BrowserContext, expect, type Request, type Route } from "@playwright/test";
import { polyterra } from "../../../apps/filament/web/src/catalog/__tests__/fixtures";
import type { Places } from "../../../apps/filament/web/src/data/places";
import { empty } from "../../../apps/filament/web/src/my-spools/__tests__/fixtures";
import type { Access } from "../../../shared/web/src/runtime/session";

const viewer: Access = { role: "member", profile: "filament-browser", version: 1, printer_ids: null };

export const emptyStock = empty;
export const emptyPlaces: Places = { places: [], not_placed: [] };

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
    if (answer) {
      try {
        return await answer(route, request, url);
      } catch (error) {
        await route.abort();
        throw error;
      }
    }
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

/** Checks only named fields from the owner's input type; fixtures supply independent answers. */
export function expectBody<T>(request: Request, fields: Partial<T>) {
  const body: unknown = request.postDataJSON();
  expect(body).toMatchObject(fields);
}
