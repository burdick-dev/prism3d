import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Design } from "../data/designs";
import { newId } from "../data/id";
import type { Bookmark, ReturnPoint } from "../location";
import { projectPath, WORKSPACE } from "../paths";

export type ItemScreen = {
  kind: "detail" | "edit" | "order" | "set_aside" | "complete" | "remove" | "linked" | "relink";
  id: string;
};
export type WorkScreen =
  | { kind: "choose" | "idea"; bookmark?: undefined }
  | { kind: "link"; bookmark?: Bookmark | undefined }
  | { kind: "pick"; projectId?: string }
  | ItemScreen;
type Screen = { kind: "list" } | WorkScreen;

type Visit = { screen: Screen; focus?: string | undefined; top?: number | undefined; handoff?: "detail" | "linked" };
const list: Visit = { screen: { kind: "list" } };

function arrival(items: Design[], point?: ReturnPoint, bookmark?: Bookmark): Visit {
  const params = new URLSearchParams(window.location.search);
  if (params.get("new") === "link") return { screen: { kind: "link", bookmark }, handoff: "detail" };
  const projectId = params.get("add");
  if (projectId) return { screen: { kind: "pick", projectId }, handoff: "linked" };
  if (!window.history.state?.design) return list;
  return restoreItem(items, point);
}

function restoreItem(items: Design[], point?: ReturnPoint): Visit {
  const item = items.find((row) => `design:${row.id}` === point?.trigger);
  if (!item) return list;
  return { screen: { kind: "detail", id: item.id }, top: point?.top };
}

function leavePicker(setVisit: (page: Visit) => void, entry: string | null) {
  if (entry || window.history.state?.projectEntry) return window.history.back();
  window.history.replaceState(window.history.state, "", WORKSPACE);
  setVisit(list);
}

function cancelsBookmark(visit: Visit, screen: Screen) {
  return visit.handoff === "detail" && screen.kind === "choose";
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
export function useDesignNavigation(items: Design[], checking: boolean, point?: ReturnPoint, bookmark?: Bookmark) {
  const [visit, setVisit] = useState(() => arrival(items, point, bookmark));
  const forward = useRef<Visit | null>(visit);
  const opener = useRef(list);
  const editor = useRef<Pick<Visit, "focus" | "top">>({});
  const entry = useRef<string | null>(window.history.state?.design ?? null);
  const section = useRef<HTMLDivElement>(null);
  const arrived = useRef(!!visit.handoff);

  useEffect(() => {
    function pop() {
      if (projectPath(window.location.pathname) !== WORKSPACE) return;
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
    if (visit.handoff === screen.kind) {
      window.history.replaceState(window.history.state, "", WORKSPACE);
      open();
    }
  }

  function show(screen: Screen, focus?: string) {
    arrived.current = true;
    if (screen.kind === "list") return leavePicker(setVisit, entry.current);
    if (cancelsBookmark(visit, screen)) return leavePicker(setVisit, entry.current);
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
