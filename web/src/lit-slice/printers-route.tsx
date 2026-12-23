import { useEffect, useRef, useState } from "react";
import { placePublished } from "./document";

export type PrintersRoute = "/" | "/timelapses" | "/plate-check/{id}" | "/overlay";

const publications: Readonly<Record<PrintersRoute, string>> = {
  "/": "printers-workshop",
  "/timelapses": "printers-timelapses",
  "/plate-check/{id}": "printers-plate-check",
  "/overlay": "printers-overlay",
};

export function placePrintersRoute(path: PrintersRoute) {
  return placePublished("printers", publications[path]);
}

export function PrintersPage({ path, printerId }: { path: PrintersRoute; printerId?: string | undefined }) {
  const outlet = useRef<HTMLDivElement>(null);
  const [state, setState] = useState<"loading" | "ready" | "unavailable">("loading");
  useEffect(() => {
    let active = true;
    let placed: HTMLElement | undefined;
    setState("loading");
    void placePrintersRoute(path).then(
      (element) => {
        if (!active || !outlet.current) return;
        const search = new URLSearchParams(window.location.search);
        if (path === "/" && search.has("prusa")) element.setAttribute("prusa-return", "");
        if (path === "/timelapses" && search.get("view") === "settings") element.setAttribute("view", "settings");
        if (printerId) element.setAttribute("printer-id", printerId);
        placed = element;
        outlet.current.append(element);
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
  }, [path, printerId]);
  return (
    <div ref={outlet}>
      {state === "loading" && <p role="status">Loading printers…</p>}
      {state === "unavailable" && (
        <p role="alert" data-error="publication_unavailable">
          Printers could not load. Reload the page to try again.
        </p>
      )}
    </div>
  );
}
