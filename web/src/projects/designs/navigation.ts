import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Design } from "../data/designs";
import { newId } from "../data/id";
import type { ReturnPoint } from "../location";
import { WORKSPACE } from "../paths";

export type ItemScreen = {
  kind: "detail" | "edit" | "order" | "set_aside" | "complete" | "remove" | "linked" | "relink";
  id: string;
};
export type WorkScreen = { kind: "choose" | "idea" | "link" } | { kind: "pick"; projectId?: string } | ItemScreen;
type Screen = { kind: "list" } | WorkScreen;

type Visit = { screen: Screen; focus?: string; top?: number; bookmarkHandoff?: boolean };
const list: Visit = { screen: { kind: "list" } };

function arrival(items: Design[], point?: ReturnPoint): Visit {
  const params = new URLSearchParams(window.location.search);
  if (params.get("new") === "link") return { screen: { kind: "link" }, bookmarkHandoff: true };
  const projectId = params.get("add");
  if (projectId) return { screen: { kind: "pick", projectId } };
  if (!window.history.state?.design) return list;
  const item = items.find((row) => `design:${row.id}` === point?.trigger);
  if (!item) return list;
  return { screen: { kind: "detail", id: item.id }, top: point?.top };
}

function leavePicker(setVisit: (page: Visit) => void) {
  if (window.history.state?.projectEntry) return window.history.back();
  window.history.replaceState(window.history.state, "", WORKSPACE);
  setVisit(list);
}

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
export function useDesignNavigation(items: Design[], checking: boolean, point?: ReturnPoint) {
  const [visit, setVisit] = useState(() => arrival(items, point));
  const forward = useRef<Visit | null>(visit);
  const opener = useRef(list);
  const editor = useRef<Pick<Visit, "focus" | "top">>({});
  const entry = useRef<string | null>(window.history.state?.design ?? null);
  const section = useRef<HTMLDivElement>(null);
  const arrived = useRef(visit.screen.kind === "pick" || visit.screen.kind === "link");

  useEffect(() => {
    function pop() {
      if (window.location.pathname !== WORKSPACE) return;
      arrived.current = true;
      const page = window.history.state?.design === entry.current ? forward.current : null;
      setVisit(page ?? opener.current);
    }
    window.addEventListener("popstate", pop);
    return () => window.removeEventListener("popstate", pop);
  }, []);

  useLayoutEffect(() => {
    if (!arrived.current || checking) return;
    arrived.current = false;
    const { focus = "", top = window.scrollY } = visit;
    const target = document.getElementById(focus);
    if (target) {
      window.scrollTo(0, top);
      target.focus();
    } else {
      window.scrollTo(0, 0);
      section.current?.focus();
    }
  }, [visit, checking]);

  function open() {
    opener.current = { ...list, ...focusPoint() };
    entry.current = newId();
    window.history.pushState({ ...window.history.state, design: entry.current }, "");
  }

  function entering(screen: WorkScreen) {
    if (visit.screen.kind === "list") return open();
    const linked = "projectId" in visit.screen && screen.kind === "linked";
    if (linked || (visit.bookmarkHandoff && screen.kind === "detail")) {
      window.history.replaceState(window.history.state, "", WORKSPACE);
      open();
    }
  }

  function show(screen: Screen, focus?: string) {
    arrived.current = true;
    if (visit.bookmarkHandoff && screen.kind === "choose") return leavePicker(setVisit);
    if (screen.kind === "list") {
      if (entry.current) return window.history.back();
      return leavePicker(setVisit);
    }
    entering(screen);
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
