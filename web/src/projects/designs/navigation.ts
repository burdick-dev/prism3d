import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { newId } from "../data/id";
import { WORKSPACE } from "../paths";

export type ItemScreen = { kind: "detail" | "edit" | "order" | "set_aside" | "complete" | "remove"; id: string };
export type WorkScreen = { kind: "choose" | "idea" | "link" } | ItemScreen;
type Screen = { kind: "list" } | WorkScreen;

type Visit = { screen: Screen; focus?: string; top?: number };
const list: Visit = { screen: { kind: "list" } };

function focusPoint() {
  return { focus: document.activeElement?.id, top: window.scrollY };
}

// Forward may revisit a design, never replay a confirmation or a deleted item.
function forwardVisit(screen: Screen): Visit | null {
  if (screen.kind === "remove") return null;
  if ("id" in screen) return { screen: { kind: "detail", id: screen.id } };
  return { screen: { kind: "choose" } };
}

// The list and the opened item share a URL. Keep private state out of the
// address and history; only this mounted profile understands the entry key.
export function useDesignNavigation() {
  const forward = useRef<Visit | null>(null);
  const [visit, setVisit] = useState(list);
  const opener = useRef(list);
  const editor = useRef<Pick<Visit, "focus" | "top">>({});
  const entry = useRef<string | null>(null);
  const section = useRef<HTMLDivElement>(null);
  const arrived = useRef(false);

  useEffect(() => {
    function pop() {
      if (window.location.pathname !== WORKSPACE) return;
      const page = window.history.state?.design === entry.current ? forward.current : null;
      setVisit(page ?? opener.current);
    }
    window.addEventListener("popstate", pop);
    return () => window.removeEventListener("popstate", pop);
  }, []);

  useLayoutEffect(() => {
    if (!arrived.current) return;
    const { focus = "", top = window.scrollY } = visit;
    const target = focus && document.getElementById(focus);
    if (target) {
      window.scrollTo(0, top);
      target.focus();
    } else {
      window.scrollTo(0, 0);
      section.current?.focus();
    }
  }, [visit]);

  function open() {
    opener.current = { ...list, ...focusPoint() };
    entry.current = newId();
    window.history.pushState({ ...window.history.state, design: entry.current }, "");
  }

  function show(screen: Screen, focus?: string) {
    arrived.current = true;
    if (screen.kind === "list") {
      window.history.back();
      return;
    }
    if (visit.screen.kind === "list") open();
    if (screen.kind === "edit") editor.current = focusPoint();
    forward.current = forwardVisit(screen);
    setVisit({ screen, ...returnPoint(visit.screen, editor.current, focus) });
  }
  return { screen: visit.screen, show, section };
}

function returnPoint(from: Screen, editor: Pick<Visit, "focus" | "top">, focus?: string) {
  return from.kind === "edit" ? editor : { focus };
}

export type Show = ReturnType<typeof useDesignNavigation>["show"];
