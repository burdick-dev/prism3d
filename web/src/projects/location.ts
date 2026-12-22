import { useCallback, useEffect, useEffectEvent, useRef, useState } from "react";
import type { SearchResult } from "./data/api";
import { newId } from "./data/id";
import { DISCOVER, LIBRARY, projectPath, UPLOADS, WORKSPACE } from "./paths";

export { DISCOVER, LIBRARY, UPLOADS, WORKSPACE };
export const IMPORT_PROJECT = `${LIBRARY}/import`;
export const ADD_DESIGN = "add-design";

export function projectAddress(id: string) {
  return `${LIBRARY}/${encodeURIComponent(id)}`;
}

export function projectId(path: string) {
  const segment = /^\/library\/([^/]+)$/.exec(path)?.[1];
  if (!segment) return null;
  try {
    return decodeURIComponent(segment);
  } catch {
    return null;
  }
}

export function uploadAddress(id: string) {
  return `${UPLOADS}/${encodeURIComponent(id)}`;
}

export function uploadId(path: string) {
  return /^\/workspace\/uploads\/([\w-]+)$/.exec(path)?.[1];
}

const pathAt = () => projectPath(window.location.pathname);
const navigation = new EventTarget();

/** Carried only through in-app navigation, never in the address or history. */
export type Bookmark = Pick<SearchResult, "title" | "url">;
export type ImportContext = { results?: SearchResult[]; bookmark?: Bookmark };

export type ReturnPoint = { trigger: string; top: number; filter: string };
type Visit = {
  path: string;
  entry: string;
  arrived: boolean;
  point?: ReturnPoint | undefined;
  importContext?: ImportContext | undefined;
};

type Navigation = { trigger: string; importContext?: ImportContext };

// Keep only an opaque ID in browser history. Queries, scroll positions and
// selected links never leave this instance of the Projects app.
function visit(arrived: boolean): Visit {
  return { path: pathAt(), entry: window.history.state?.projectEntry ?? "initial", arrived };
}

function inLibrary(path: string) {
  return path === LIBRARY || path.startsWith(`${LIBRARY}/`);
}

const lists = new Set([LIBRARY, WORKSPACE, UPLOADS]);

function remember(positions: Map<string, ReturnPoint>, from: Visit, to: Visit, point: ReturnPoint) {
  // Cancelling a handoff returns to the project button. Keep the earlier
  // list's search, scroll and selection separately for Back to Library.
  if (point.trigger === ADD_DESIGN) {
    positions.set(`${ADD_DESIGN}:${from.entry}`, point);
    return;
  }
  rememberList(positions, from, to, point);
}

function rememberList(positions: Map<string, ReturnPoint>, from: Visit, to: Visit, point: ReturnPoint) {
  if (lists.has(from.path)) positions.set(from.entry, point);
  if (![from.path, to.path].every(inLibrary)) return;
  // Carry the original list position through detail and import so explicit
  // Back to Library and Cancel work after browser Forward as well.
  const origin = positions.get(from.entry);
  if (origin) positions.set(to.entry, origin);
}

function returnPoint(positions: Map<string, ReturnPoint>, from: Visit, to: Visit) {
  const handoff = from.path === WORKSPACE ? positions.get(`${ADD_DESIGN}:${to.entry}`) : undefined;
  return handoff ?? positions.get(to.entry);
}

export function useReturnFocus(point: ReturnPoint | undefined, ready: boolean) {
  useEffect(() => {
    if (!point || !ready) return;
    const links = document.querySelectorAll<HTMLAnchorElement>("main a[data-project-link]");
    const link = Array.from(links).find((anchor) => anchor.dataset["projectLink"] === point.trigger);
    if (!link) {
      document.querySelector<HTMLElement>("main [aria-current='page']")?.focus();
      return;
    }
    window.scrollTo(0, point.top);
    link.focus({ preventScroll: true });
  }, [point, ready]);
}

function useProfileChange(reset: () => void) {
  const lastScope = useRef<string>(undefined);
  return useCallback(
    (scope: string) => {
      if (lastScope.current && lastScope.current !== scope) reset();
      lastScope.current = scope;
    },
    [reset],
  );
}

export function useProjectsLocation() {
  const positions = useRef(new Map<string, ReturnPoint>());
  const [location, setLocation] = useState(() => visit(false));
  const [filter, setFilter] = useState("");
  const reset = useCallback(() => {
    positions.current.clear();
    setLocation((current) => ({ ...current, point: undefined, importContext: undefined }));
    setFilter("");
  }, []);
  const onScope = useProfileChange(reset);
  const update = useEffectEvent((event: Event) => {
    const next = visit(true);
    if (next.path === location.path) return;
    if (event instanceof CustomEvent) {
      const { trigger, importContext }: Navigation = event.detail;
      next.importContext = importContext;
      remember(positions.current, location, next, { trigger, top: window.scrollY, filter });
    }
    next.point = returnPoint(positions.current, location, next);
    setFilter(next.point?.filter ?? "");
    setLocation(next);
  });
  useEffect(() => {
    navigation.addEventListener("navigate", update);
    window.addEventListener("popstate", update);
    return () => {
      navigation.removeEventListener("navigate", update);
      window.removeEventListener("popstate", update);
    };
  }, []);
  return { ...location, filter, setFilter, onScope };
}

export function navigateProjects(to: string, replace = false, importContext?: ImportContext, trigger = to) {
  if (to === window.location.pathname + window.location.search) return;
  const state = { projectEntry: newId() };
  if (replace) window.history.replaceState(state, "", to);
  else window.history.pushState(state, "", to);
  navigation.dispatchEvent(new CustomEvent("navigate", { detail: { importContext, trigger } }));
}
