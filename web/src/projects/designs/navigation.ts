import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { newId } from "../data/id";
import { WORKSPACE } from "../paths";

export type Screen =
  | { kind: "list" | "choose" | "idea" | "link" }
  | { kind: "detail" | "edit" | "order" | "set_aside" | "complete" | "remove"; id: string };

type Visit = { screen: Screen; focus?: string; top?: number };
const list: Visit = { screen: { kind: "list" } };

// The list and the opened item share a URL. Keep private state out of the
// address and history; only this mounted profile understands the entry key.
export function useDesignNavigation() {
  const pages = useRef(new Map<string, Visit>());
  const [visit, setVisit] = useState(list);
  const opener = useRef(list);
  const editor = useRef<Pick<Visit, "focus" | "top">>({});
  const current = useRef<string | null>(null);
  const section = useRef<HTMLDivElement>(null);
  const arrived = useRef(false);

  useEffect(() => {
    function pop() {
      if (window.location.pathname !== WORKSPACE) return;
      const key = window.history.state?.design;
      const page = pages.current.get(key);
      current.current = page ? key : null;
      setVisit(page ?? opener.current);
    }
    window.addEventListener("popstate", pop);
    return () => window.removeEventListener("popstate", pop);
  }, []);

  useLayoutEffect(() => {
    if (!arrived.current) return;
    const target = visit.focus && document.getElementById(visit.focus);
    if (target) {
      window.scrollTo(0, visit.top ?? window.scrollY);
      target.focus();
    } else {
      window.scrollTo(0, 0);
      section.current?.focus();
    }
  }, [visit]);

  function show(screen: Screen, focus?: string) {
    arrived.current = true;
    if (screen.kind === "list") {
      if (current.current) window.history.back();
      else setVisit(list);
      return;
    }
    if (!current.current) {
      opener.current = { ...list, focus: document.activeElement?.id, top: window.scrollY };
      pages.current.clear();
      current.current = newId();
      window.history.pushState({ ...window.history.state, design: current.current }, "");
    }
    if (screen.kind === "edit") {
      editor.current = { focus: document.activeElement?.id, top: window.scrollY };
    }
    // Forward may revisit a design, never replay a completed confirmation.
    const entry = "id" in screen ? { kind: "detail" as const, id: screen.id } : { kind: "choose" as const };
    if (screen.kind === "remove") pages.current.delete(current.current);
    else pages.current.set(current.current, { screen: entry });
    const returning = visit.screen.kind === "edit" && screen.kind === "detail";
    setVisit({ screen, ...(returning ? editor.current : { focus }) });
  }
  return { screen: visit.screen, show, section };
}

export type Show = ReturnType<typeof useDesignNavigation>["show"];
