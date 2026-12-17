import { useEffect, useState } from "react";
import type { SearchResult } from "./data/api";

export const LIBRARY = "/projects/library";
export const IMPORT_PROJECT = `${LIBRARY}/import`;
export const DISCOVER = "/projects/";

export function projectAddress(id: string) {
  return `${LIBRARY}/${encodeURIComponent(id)}`;
}

export function projectId(path: string) {
  const segment = /^\/projects\/library\/([^/]+)$/.exec(path)?.[1];
  if (!segment) return null;
  try {
    return decodeURIComponent(segment);
  } catch {
    return null;
  }
}

const pathAt = () => window.location.pathname.replace(/\/+$/, "");
const navigation = new EventTarget();

/** Carried only through in-app navigation, never in the address or history. */
export type ImportContext = { results: SearchResult[]; source?: string };

export function useProjectsLocation() {
  const [location, setLocation] = useState<{ path: string; arrived: boolean; importContext?: ImportContext }>(() => ({
    path: pathAt(),
    arrived: false,
  }));
  useEffect(() => {
    function update(event: Event) {
      const path = pathAt();
      const importContext = event instanceof CustomEvent ? (event.detail as ImportContext | undefined) : undefined;
      setLocation((current) => (current.path === path ? current : { path, arrived: true, importContext }));
    }
    navigation.addEventListener("navigate", update);
    window.addEventListener("popstate", update);
    return () => {
      navigation.removeEventListener("navigate", update);
      window.removeEventListener("popstate", update);
    };
  }, []);
  return location;
}

export function navigateProjects(to: string, replace = false, importContext?: ImportContext) {
  if (to === window.location.pathname + window.location.search) return;
  if (replace) window.history.replaceState(null, "", to);
  else window.history.pushState(null, "", to);
  navigation.dispatchEvent(new CustomEvent("navigate", { detail: importContext }));
}
