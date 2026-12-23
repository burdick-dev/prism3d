import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";
import {
  DISCOVER,
  IMPORT_PROJECT,
  inWorkspace,
  LIBRARY,
  type ProjectNavigation,
  projectId,
  projectLink,
  UPLOADS,
} from "../../screen/navigation";
import { RouteMemory, type Visit, visit } from "../../screen/route-memory";
import { banner, librarySections } from "../../screen/ui";
import "./page.css";

type Placement = { tag: string; inputs: Record<string, unknown> };

function placement({ path, point, importContext: context, arrived }: Visit, filter: string): Placement | undefined {
  if (inWorkspace(path)) {
    return path === UPLOADS || path.startsWith(`${UPLOADS}/`)
      ? { tag: "projects-print-uploads", inputs: { path, point, arrived } }
      : { tag: "projects-my-designs", inputs: { point, context } };
  }
  if (path === DISCOVER) return { tag: "projects-discover", inputs: { arrived } };
  if (path === LIBRARY) return { tag: "projects-library", inputs: { filter, arrived, point } };
  if (path === IMPORT_PROJECT) return { tag: "projects-import-project", inputs: { arrived, context } };
  const id = projectId(path);
  return id ? { tag: "projects-project-detail", inputs: { point, arrived, projectId: id } } : undefined;
}

/** The page owns only the visit and which owner element is placed for it. */
class ProjectsPage extends LitElement {
  static override properties = {
    runtime: { attribute: false },
    standalone: { type: Boolean },
  };

  declare runtime: BrowserRuntime | undefined;
  declare standalone: boolean;
  readonly #memory = new RouteMemory();
  #visit: Visit | undefined;
  #screen: HTMLElement | undefined;
  #tag: string | undefined;
  #placementFailed = false;
  #loading: symbol | undefined;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.#visit = visit(this.ownerDocument, false);
    this.ownerDocument.addEventListener("projects-navigate", this.#navigate);
    this.ownerDocument.defaultView?.addEventListener("popstate", this.#navigate);
    this.#show(this.#visit);
  }

  override disconnectedCallback() {
    this.ownerDocument.removeEventListener("projects-navigate", this.#navigate);
    this.ownerDocument.defaultView?.removeEventListener("popstate", this.#navigate);
    this.#loading = undefined;
    super.disconnectedCallback();
  }

  protected override updated(changed: PropertyValues) {
    if (changed.has("standalone")) this.#announce();
    if (!this.#loading && !this.#screen && !this.#placementFailed && this.#visit?.arrived) {
      this.querySelector<HTMLElement>(".project-missing-title")?.focus();
    }
  }

  #navigate = (event: Event) => {
    const previous = this.#visit;
    const next = visit(this.ownerDocument, true);
    if (!previous || previous.path === next.path) return;
    const navigation = event instanceof CustomEvent ? (event.detail as ProjectNavigation) : undefined;
    this.#memory.move(previous, next, this.ownerDocument.defaultView?.scrollY ?? 0, navigation);
    this.#visit = next;
    this.#show(next);
  };

  #show(current: Visit) {
    const target = placement(current, this.#memory.filter);
    if (target?.tag === "projects-print-uploads" && this.#tag === target.tag && this.#screen) {
      Object.assign(this.#screen, target.inputs);
      this.#announce();
      return;
    }
    this.#screen = undefined;
    this.#placementFailed = false;
    this.#tag = target?.tag;
    this.#loading = target ? Symbol(target.tag) : undefined;
    this.#announce();
    this.requestUpdate();
    if (!target) return;
    const runtime = this.runtime ?? runtimeFor(this.ownerDocument);
    const loading = this.#loading;
    void runtime.place("projects", target.tag).then(
      (screen) => {
        if (this.#loading !== loading || !this.isConnected) return;
        Object.assign(screen, target.inputs);
        if (this.runtime) Object.assign(screen, { runtime });
        this.#screen = screen;
        this.#loading = undefined;
        this.requestUpdate();
      },
      () => {
        if (this.#loading !== loading || !this.isConnected) return;
        this.#placementFailed = true;
        this.#loading = undefined;
        this.requestUpdate();
      },
    );
  }

  #announce() {
    if (!this.#visit) return;
    const destination = inWorkspace(this.#visit.path) ? "Workspace" : "Library";
    this.ownerDocument.title = `${destination} · ${this.standalone ? "Projects" : "Prism3D"}`;
    this.dispatchEvent(new CustomEvent("projects-destination", { detail: destination, bubbles: true }));
  }

  #scope = (event: CustomEvent<string>) => {
    if (this.#visit) this.#memory.scope(this.#visit, event.detail);
  };

  #filter = (event: CustomEvent<string>) => {
    this.#memory.filter = event.detail;
  };

  protected override render() {
    const path = this.#visit?.path ?? LIBRARY;
    return html`${
      inWorkspace(path) || path === DISCOVER
        ? nothing
        : html`<h1 class="projects-page-title">Library</h1>${librarySections(false, "projects-page-chip")}`
    }
      <div class="projects-outlet" @projects-scope=${this.#scope} @projects-filter=${this.#filter}>
        ${this.#content()}
      </div>`;
  }

  #content() {
    if (this.#placementFailed) return banner("Projects could not load. Reload the page to try again.");
    if (this.#screen) return this.#screen;
    if (this.#loading) return html`<p role="status">Loading Projects…</p>`;
    return html`<h2 class="project-missing-title" tabindex="-1">Project not found</h2>
      ${projectLink(LIBRARY, "← Back to Library")}
      ${banner("Project not found. It may no longer be available in your Library.", "project_not_found")}`;
  }
}

export { ProjectsPage as element };
