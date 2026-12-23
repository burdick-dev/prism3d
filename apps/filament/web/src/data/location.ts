import { appHref, appPath } from "../app-path";
import { capabilities } from "../host";
import { CATALOG, MY_SPOOLS } from "./remembered-search";

export const FROM_PRINTERS = "from=printers";
export const navigationEvent = "filament:navigate";

/** This app changes its own address without discarding the document's data runtime. */
export function navigate(to: string, replace = false) {
  const target = appHref(to);
  const { pathname, search, hash } = window.location;
  if (target === pathname + search + hash) return;
  if (replace) window.history.replaceState(null, "", target);
  else window.history.pushState(null, "", target);
  window.dispatchEvent(new Event(navigationEvent));
}

export function currentPlace() {
  const { search } = window.location;
  const path = appPath().replace(/\/+$/, "");
  const params = new URLSearchParams(search);
  if (capabilities().printers) return { path, search };
  if ((path === "/filament" || path === MY_SPOOLS) && params.get("in") === "printers") {
    params.delete("in");
  }
  if (path.startsWith(`${CATALOG}/`)) params.delete("from");
  const text = params.toString();
  return { path, search: text ? `?${text}` : "" };
}

/** Only the arriving screen can take focus; filter edits and initial loads don't. */
export function focusArrival(heading: HTMLElement | null | undefined, ready = true) {
  const route = heading?.closest("[data-filament-arrival]");
  if (!route || !heading || !ready) return;
  route.removeAttribute("data-filament-arrival");
  heading.focus();
}
