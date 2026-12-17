import { useEffect, useState } from "react";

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

export function useProjectsLocation() {
  const [location, setLocation] = useState(() => ({ path: pathAt(), arrived: false }));
  useEffect(() => {
    function update() {
      const path = pathAt();
      setLocation((current) => (current.path === path ? current : { path, arrived: true }));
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

export function navigateProjects(to: string, replace = false) {
  if (to === window.location.pathname + window.location.search) return;
  if (replace) window.history.replaceState(null, "", to);
  else window.history.pushState(null, "", to);
  navigation.dispatchEvent(new Event("navigate"));
}
