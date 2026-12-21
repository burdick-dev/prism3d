// The filament app's address. Its pages change without loading the page again; Back and Forward
// move between them.

import { useEffect, useRef, useSyncExternalStore } from "react";
import { appHref, appPath } from "../../app-path";
import { useFilamentCapabilities } from "../host";
import { CATALOG, MY_SPOOLS } from "./remembered-search";

export type Place = { path: string; search: string };

/** Added to a spool page's address after adding the spool in a printer's slot, so its back link goes to Printers. */
export const FROM_PRINTERS = "from=printers";

const changed = new Set<() => void>();

function subscribe(listener: () => void) {
  changed.add(listener);
  window.addEventListener("popstate", listener);
  return () => {
    changed.delete(listener);
    window.removeEventListener("popstate", listener);
  };
}

const href = () => appPath() + window.location.search;

/** Goes to `to` in the app. `replace` keeps Back from returning to the address being left. */
export function navigate(to: string, replace = false) {
  if (to === href()) return;
  if (replace) window.history.replaceState(null, "", appHref(to));
  else window.history.pushState(null, "", appHref(to));
  for (const listener of changed) listener();
}

/** The current address, kept up to date. */
export function usePlace(): Place {
  const current = useSyncExternalStore(subscribe, href);
  const url = new URL(current, window.location.origin);
  const path = url.pathname.replace(/\/+$/, "");
  if (!useFilamentCapabilities().printers) {
    // Don't remember a hidden filter or carry a printer slot through the catalog.
    if ((path === "/filament" || path === MY_SPOOLS) && url.searchParams.get("in") === "printers") {
      url.searchParams.delete("in");
    }
    if (path.startsWith(`${CATALOG}/`)) url.searchParams.delete("from");
  }
  return { path, search: url.search };
}

/** Set when the app has moved to another page, until that page's heading takes focus. */
let arriving = false;

/**
 * Notes the page being shown. A different page from the last one (a link, Back or Forward) is an
 * arrival; a changed search on the same page is not, so editing a filter keeps its focus.
 */
export function useArrivals(path: string) {
  const shown = useRef<string | null>(null);
  if (shown.current !== null && shown.current !== path) arriving = true;
  shown.current = path;
}

/**
 * Gives a page's heading focus when the app has just moved to that page, once `ready`, so
 * keyboard and screen-reader users start at the new page instead of at the top of the document.
 */
export function useArrivalFocus<T extends HTMLElement>(ready = true) {
  const heading = useRef<T>(null);
  useEffect(() => {
    if (!ready || !arriving || !heading.current) return;
    arriving = false;
    heading.current.focus();
  }, [ready]);
  return heading;
}

/** Moves the page to its top when `key` changes, as a page load would. */
export function useTopOn(key: string) {
  useEffect(() => {
    if (key) window.scrollTo?.(0, 0);
  }, [key]);
}
