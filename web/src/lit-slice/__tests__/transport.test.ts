import { afterEach, expect, test } from "bun:test";
import { fakeApi } from "../../__tests__/fake-api";
import { displayProfile } from "../../app-path";
import { releaseFetch } from "../transport";

const root = document.documentElement;
const prefix = "/api/hassio_ingress/test-session";
const address = `${prefix}/api/people`;

function ingress() {
  root.dataset["filamentHost"] = "home-assistant";
  root.dataset["ingressPath"] = prefix;
}

afterEach(() => {
  delete root.dataset["filamentHost"];
  delete root.dataset["ingressPath"];
  displayProfile(undefined);
});

test("requests beneath ingress preserve the verified profile at the owning API", async () => {
  ingress();
  displayProfile("profile-a");
  fakeApi({
    [`GET ${address}`]: ({ headers }) =>
      headers.get("X-Filament-If-Profile") === "profile-a" ? { status: 204 } : { status: 401 },
  });
  expect((await releaseFetch(address, {})).status).toBe(204);
});

test.each([
  { status: 401, refused: false, denied: 401 },
  { status: 403, refused: true, denied: 403 },
  { status: 503, refused: true, denied: 503 },
  { status: 403, refused: false, denied: undefined },
  { status: 503, refused: false, denied: undefined },
])("a $status marked $refused reports only an ingress admission failure", async ({ status, refused, denied }) => {
  ingress();
  fakeApi({ [`GET ${address}`]: { status, headers: refused ? { "X-Filament-Access": "denied" } : {} } });
  const events: unknown[] = [];
  const observe = (event: Event) => {
    if (event instanceof CustomEvent) events.push(event.detail);
  };
  window.addEventListener("prism3d:ingress-denied", observe);
  try {
    expect((await releaseFetch(address, {})).status).toBe(status);
    expect(events).toEqual(denied === undefined ? [] : [denied]);
  } finally {
    window.removeEventListener("prism3d:ingress-denied", observe);
  }
});

test("local Settings returns to the requested category and anchor after a session refusal", async () => {
  window.history.replaceState(null, "", "/settings?category=filament#invoice-reading");
  const api = fakeApi({ "GET /api/people": { status: 401 } });
  expect((await releaseFetch("/api/people", {})).status).toBe(401);
  expect(api.navigations()).toEqual(["/login?next=%2Fsettings%3Fcategory%3Dfilament%23invoice-reading"]);
});
