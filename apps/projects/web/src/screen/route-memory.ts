import {
  ADD_DESIGN,
  type ImportContext,
  inLibrary,
  LIBRARY,
  type ProjectNavigation,
  projectPath,
  type ReturnPoint,
  UPLOADS,
  WORKSPACE,
} from "./navigation";

export interface Visit {
  path: string;
  entry: string;
  arrived: boolean;
  point?: ReturnPoint | undefined;
  importContext?: ImportContext | undefined;
}

export function visit(page: Document, arrived: boolean): Visit {
  const path = projectPath(page.location.pathname, page);
  const entry = page.defaultView?.history.state?.projectEntry;
  return { path: path === "" || path === "/index.html" ? LIBRARY : path, entry: entry ?? "initial", arrived };
}

const lists = new Set([LIBRARY, WORKSPACE, UPLOADS]);

export class RouteMemory {
  #positions = new Map<string, ReturnPoint>();
  #scope: string | undefined;
  filter = "";

  move(from: Visit, to: Visit, top: number, navigation?: ProjectNavigation) {
    if (navigation) {
      to.importContext = navigation.importContext;
      this.#remember(from, to, { trigger: navigation.trigger, top, filter: this.filter });
    }
    const handoff = from.path === WORKSPACE ? this.#positions.get(`${ADD_DESIGN}:${to.entry}`) : undefined;
    to.point = handoff ?? this.#positions.get(to.entry);
    this.filter = to.point?.filter ?? "";
  }

  /** In-memory links and choices from the previous identity must not cross an owner scope change. */
  scope(visit: Visit, scope: string) {
    if (this.#scope && this.#scope !== scope) {
      this.#positions.clear();
      this.filter = "";
      visit.importContext = undefined;
      visit.point = undefined;
    }
    this.#scope = scope;
  }

  #remember(from: Visit, to: Visit, point: ReturnPoint) {
    // Cancelling a handoff returns to the project button. Keep the Library list's earlier position separately.
    if (point.trigger === ADD_DESIGN) {
      this.#positions.set(`${ADD_DESIGN}:${from.entry}`, point);
      return;
    }
    if (lists.has(from.path)) this.#positions.set(from.entry, point);
    if (inLibrary(from.path) && inLibrary(to.path)) {
      const origin = this.#positions.get(from.entry);
      if (origin) this.#positions.set(to.entry, origin);
    }
  }
}
