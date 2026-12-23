import { useEffect, useRef, useState } from "react";
import { placePublished } from "./document";

/** Place the built Production screen in the current Workshop entry. */
export function ProductionRoute() {
  const outlet = useRef<HTMLDivElement>(null);
  const [state, setState] = useState<"loading" | "ready" | "unavailable">("loading");
  useEffect(() => {
    const mount = outlet.current;
    if (!mount) return;
    let active = true;
    let placed: HTMLElement | undefined;
    void placePublished("production", "production-page").then(
      (element) => {
        if (!active) return;
        placed = element;
        mount.append(element);
        setState("ready");
      },
      () => {
        if (active) setState("unavailable");
      },
    );
    return () => {
      active = false;
      placed?.remove();
    };
  }, []);
  return (
    <div ref={outlet}>
      {state === "loading" && <p role="status">Loading Production…</p>}
      {state === "unavailable" && <p role="alert">Production could not load. Reload the page to try again.</p>}
    </div>
  );
}
