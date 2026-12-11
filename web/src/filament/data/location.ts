// The filament app's address. Its pages change without loading the page again; Back and Forward
// move between them.

import { useEffect, useSyncExternalStore } from "react";

export type Place = { path: string; search: string };

const changed = new Set<() => void>();

function subscribe(listener: () => void) {
  changed.add(listener);
  window.addEventListener("popstate", listener);
  return () => {
    changed.delete(listener);
    window.removeEventListener("popstate", listener);
  };
}

const href = () => window.location.pathname + window.location.search;

/** Goes to `to` in the app. `replace` keeps Back from returning to the address being left. */
export function navigate(to: string, replace = false) {
  if (to === href()) return;
  if (replace) window.history.replaceState(null, "", to);
  else window.history.pushState(null, "", to);
  for (const listener of changed) listener();
}

/** The current address, kept up to date. */
export function usePlace(): Place {
  const current = useSyncExternalStore(subscribe, href);
  const url = new URL(current, window.location.origin);
  return { path: url.pathname.replace(/\/+$/, ""), search: url.search };
}

/** Moves the page to its top when `key` changes, as a page load would. */
export function useTopOn(key: string) {
  useEffect(() => {
    if (key) window.scrollTo?.(0, 0);
  }, [key]);
}
