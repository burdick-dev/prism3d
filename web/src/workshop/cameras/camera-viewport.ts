import { useSyncExternalStore } from "react";

// Match the Workshop's narrow layout and touch-first controls.
export const CAMERA_PHONE_QUERY = "(width < 720px)";
const touch = "(pointer: coarse)";

function desktop() {
  return !window.matchMedia(CAMERA_PHONE_QUERY).matches && !window.matchMedia(touch).matches;
}

function subscribe(change: () => void) {
  const queries = [window.matchMedia(CAMERA_PHONE_QUERY), window.matchMedia(touch)];
  for (const query of queries) query.addEventListener("change", change);
  return () => {
    for (const query of queries) query.removeEventListener("change", change);
  };
}

export function useCanFloatCamera() {
  return useSyncExternalStore(subscribe, desktop);
}
