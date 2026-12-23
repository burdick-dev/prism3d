import { afterEach } from "bun:test";
import { screen, within } from "@testing-library/dom";
import { type fakeApi, mount } from "../../__tests__/fixture";
import { appHref } from "../../app-path";
import { navigationEvent } from "../../data/location";

export const path = "/api/filament/places";
export const page = "/filament/places";
export const streamPath = "/api/filament/events";
export type Routes = NonNullable<Parameters<typeof fakeApi>[0]>;
type Options = NonNullable<Parameters<typeof mount>[2]>;

export const region = (name: string) => within(screen.getByRole("region", { name }));
export const dialog = () => within(screen.getByRole("dialog"));

/** Bun associates hooks with the importing test file, not all users of a cached fixture module. */
export function usePlaceFixture() {
  afterEach(() => {
    document.body.replaceChildren();
    window.history.replaceState(null, "", "/");
    delete document.documentElement.dataset["filamentHost"];
    delete document.documentElement.dataset["ingressPath"];
  });
}

export function mountPlaces(routes: Routes, options: Options = {}) {
  window.history.replaceState(null, "", appHref(page));
  return mount("filament-places", routes, { narrow: false, ...options });
}

export async function mountDetail(code: string, search: string, routes: Routes, options: Options = {}) {
  const url = `${page}/${code}${search}`;
  window.history.replaceState(null, "", appHref(url));
  const shown = await mount("filament-place-detail", routes, {
    narrow: false,
    ...options,
    attributes: { "record-id": code, search: window.location.search },
  });
  // Echo the route contract ("search" attribute) without placing the layout or host shell.
  window.addEventListener(
    navigationEvent,
    () => {
      if (shown.element.isConnected) shown.element.setAttribute("search", window.location.search);
    },
    { signal: routeLifetime(shown.element) },
  );
  return shown;
}

function routeLifetime(element: HTMLElement) {
  const lifetime = new AbortController();
  const watcher = new MutationObserver(() => {
    if (!element.isConnected) {
      lifetime.abort();
      watcher.disconnect();
    }
  });
  watcher.observe(document.body, { childList: true });
  return lifetime.signal;
}
