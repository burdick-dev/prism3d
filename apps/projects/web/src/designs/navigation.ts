import { newId } from "../screen/id";
import { type Bookmark, projectPath, type ReturnPoint, WORKSPACE } from "../screen/navigation";
import { projectsHref } from "../screen/owner";
import type { Design, DesignId } from "./model";

export interface ItemScreen {
  readonly kind: "detail" | "edit" | "order" | "set_aside" | "complete" | "remove" | "linked" | "relink";
  readonly id: DesignId;
}

export type Screen =
  | { kind: "list" | "choose" | "idea" }
  | { kind: "link"; bookmark?: Bookmark | undefined }
  | { kind: "pick"; projectId?: string }
  | ItemScreen;

interface Focus {
  readonly focus?: string | undefined;
  readonly top?: number | undefined;
}

interface Visit extends Focus {
  readonly screen: Screen;
  readonly handoff?: "detail" | "linked";
}

const list: Visit = { screen: { kind: "list" } };

function entry(view: Window): string | null {
  const value: unknown = view.history.state?.design;
  return typeof value === "string" ? value : null;
}

function arrival(view: Window, items: readonly Design[], point?: ReturnPoint, bookmark?: Bookmark): Visit {
  const params = new URLSearchParams(view.location.search);
  if (params.get("new") === "link") return { screen: { kind: "link", bookmark }, handoff: "detail" };
  const projectId = params.get("add");
  if (projectId) return { screen: { kind: "pick", projectId }, handoff: "linked" };
  const item = entry(view) && items.find((row) => `design:${row.id}` === point?.trigger);
  return item ? { screen: { kind: "detail", id: item.id }, top: point?.top } : list;
}

function forwardVisit(screen: Screen): Visit | null {
  if (screen.kind === "remove") return null;
  if ("id" in screen) return { screen: { kind: "detail", id: screen.id } };
  return { screen: { kind: "choose" } };
}

// Only an opaque entry key goes in history. A new personal scope cannot decode it.
export class DesignNavigation {
  private visit: Visit;
  private forward: Visit | null;
  private opener = list;
  private editor: Focus = {};
  private entry: string | null;
  private focus: Focus | undefined;

  constructor(
    private readonly page: Document,
    private readonly view: Window,
    items: readonly Design[],
    point?: ReturnPoint,
    bookmark?: Bookmark,
  ) {
    this.visit = arrival(view, items, point, bookmark);
    this.forward = this.visit;
    this.entry = entry(view);
    if (this.visit.handoff) this.focus = this.visit;
  }

  get screen() {
    return this.visit.screen;
  }

  pop() {
    if (projectPath(this.view.location.pathname, this.page) !== WORKSPACE) return false;
    const next = entry(this.view) === this.entry ? this.forward : null;
    this.arrive(next ?? this.opener);
    return true;
  }

  show(screen: Screen, focus?: string) {
    if (screen.kind === "list" || (this.visit.handoff === "detail" && screen.kind === "choose")) {
      return this.leave();
    }
    this.enter(screen);
    if (screen.kind === "edit") this.editor = this.focusPoint();
    this.forward = forwardVisit(screen);
    this.arrive({ screen, ...(this.visit.screen.kind === "edit" ? this.editor : { focus }) });
    return true;
  }

  restoreFocus(root: HTMLElement, section: HTMLElement | null) {
    if (!this.focus) return;
    const { focus, top = this.view.scrollY } = this.focus;
    this.focus = undefined;
    const target = focus ? this.page.getElementById(focus) : null;
    if (target && root.contains(target)) {
      this.view.scrollTo(0, top);
      target.focus({ preventScroll: true });
    } else {
      this.view.scrollTo(0, 0);
      section?.focus({ preventScroll: true });
    }
  }

  private focusPoint(): Focus {
    return { focus: this.page.activeElement?.id, top: this.view.scrollY };
  }

  private arrive(visit: Visit) {
    this.visit = visit;
    this.focus = visit;
  }

  private open() {
    this.opener = { ...list, ...this.focusPoint() };
    this.entry = newId();
    this.view.history.pushState({ ...this.view.history.state, design: this.entry }, "");
  }

  private enter(screen: Screen) {
    if (this.visit.screen.kind === "list") this.open();
    if (this.visit.handoff === screen.kind) {
      this.view.history.replaceState(this.view.history.state, "", projectsHref(this.page, WORKSPACE));
      this.open();
    }
  }

  private leave() {
    if (this.entry || this.view.history.state?.projectEntry) {
      this.view.history.back();
      return false;
    }
    this.view.history.replaceState(this.view.history.state, "", projectsHref(this.page, WORKSPACE));
    this.arrive(list);
    return true;
  }
}
