import { type BrowserRuntime, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";
import { type Library, LibraryReadError, libraryResource } from "../../screen/library";
import { DISCOVER, projectLink, type ReturnPoint, restoreReturnFocus, signInHref } from "../../screen/navigation";
import { projectsIngress } from "../../screen/owner";
import { banner, importLink } from "../../screen/ui";
import { savedProjects } from "./rows";
import "./library.css";

class ProjectsLibrary extends LitElement {
  static override properties = {
    runtime: { attribute: false },
    arrived: { type: Boolean },
    point: { attribute: false },
    filter: { attribute: false },
  };
  declare runtime: BrowserRuntime | undefined;
  declare arrived: boolean;
  declare point: ReturnPoint | undefined;
  declare filter: string | undefined;

  readonly #library = new ResourceController<Library>(this);
  #bound: BrowserRuntime | undefined;
  #returnFocused = false;
  readonly #failedCovers = new Set<string>();

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate() {
    const runtime = this.runtime ?? runtimeFor(this.ownerDocument);
    if (this.#bound === runtime) return;
    this.#bound = runtime;
    this.#library.use(runtime, libraryResource());
  }

  protected override updated(changed: PropertyValues) {
    if (changed.has("arrived") && this.arrived && !this.point) this.querySelector<HTMLElement>("h2")?.focus();
    if (this.#returnFocused || !this.point || this.#library.value?.status !== "ready") return;
    this.#returnFocused = true;
    restoreReturnFocus(this, this.point);
  }

  #setFilter(value: string) {
    this.filter = value;
    this.dispatchEvent(new CustomEvent("projects-filter", { detail: value, bubbles: true }));
  }

  #input = (event: Event) => {
    if (event.target instanceof HTMLInputElement) this.#setFilter(event.target.value);
  };

  #clear = () => {
    this.#setFilter("");
    this.querySelector<HTMLInputElement>("input[type=search]")?.focus();
  };

  #coverFailed = (source: string) => {
    this.#failedCovers.add(source);
    this.requestUpdate();
  };

  #signIn() {
    return html`<section class="card projects-library-panel">
      ${libraryBanner("Library requires sign-in. Sign in again to continue.")}
      ${
        projectsIngress(this.ownerDocument)
          ? nothing
          : html`<a class="projects-library-open" href=${signInHref(this.ownerDocument)}>Sign in</a>`
      }
    </section>`;
  }

  protected override render() {
    const view = this.#library.value;
    const status = readFailure(view);
    if (view?.status === "signed-out" || status === 401) return this.#signIn();
    const data = view && "data" in view && status !== 403 ? view.data : undefined;
    return this.#libraryView(data, view?.status);
  }

  #libraryView(data: Library | undefined, status: string | undefined) {
    return html`<header class="projects-library-heading"><div>
        <h2 class="projects-library-title" tabindex="-1">Projects</h2>
        <p class="projects-library-heading-note">Browse the projects you’ve saved.</p>
      </div>${data?.storage_configured ? importLink(undefined, "projects-library-open") : nothing}</header>
      ${this.#feedback(status, Boolean(data))}
      ${data ? this.#contents(data) : nothing}`;
  }

  #feedback(status: string | undefined, stale: boolean) {
    if (!status || status === "loading") return html`<p role="status">Loading Library…</p>`;
    if (status === "not-installed") return libraryBanner("Projects is not installed.");
    if (status !== "failed") return nothing;
    return html`<section class="card projects-library-panel">
      ${
        stale
          ? libraryBanner("Could not refresh the Library. Saved projects shown may be out of date.", "refresh_failed")
          : libraryBanner("Could not load the Library.", "load_failed")
      }
      <button class="secondary projects-library-button" type="button" @click=${() => this.#library.retry()}>Try again</button>
    </section>`;
  }

  #contents({ projects, storage_configured: canImport }: Library) {
    return html`${canImport === false ? noStorage() : nothing}
      ${projects.length ? this.#list(projects) : emptyLibrary(canImport)}`;
  }

  #list(projects: Library["projects"]) {
    const query = this.filter ?? "";
    const needle = query.trim().toLowerCase();
    const matches = projects.filter(({ title, creator, license, source_url }) =>
      [title, creator, license, source_url].some((value) => value?.toLowerCase().includes(needle)),
    );
    return html`<section class="projects-library-results" aria-label="Saved projects">
      <label class="projects-library-search">Search projects
        <input class="projects-library-search-input" type="search"
          placeholder="Title, creator, license or source" .value=${query} @input=${this.#input}>
      </label>
      ${savedProjects(matches, this.#clear, {
        page: this.ownerDocument,
        runtime: this.#bound,
        thumbnail: true,
        failed: this.#failedCovers,
        onError: this.#coverFailed,
        frameClass: "projects-library-cover",
        imageClass: "projects-library-cover-image",
      })}
    </section>`;
  }
}

function readFailure(value: ResourceController<Library>["value"]) {
  return value?.status === "failed" && value.error instanceof LibraryReadError ? value.error.status : undefined;
}

function libraryBanner(content: unknown, code?: string) {
  return banner(content, code, "projects-library-banner");
}

function noStorage() {
  return libraryBanner(
    html`Add a storage location in Settings → Library to enable imports.
    <a href="https://github.com/burdick-dev/prism3d/blob/main/docs/guides/projects-library.md"
      target="_blank" rel="noreferrer">Set up Library</a>`,
    "no_storage_location",
  );
}

function emptyLibrary(canImport: boolean) {
  return html`<section class="card projects-library-panel">
    <h3 class="projects-library-subtitle">No saved projects yet</h3>
    <p class="projects-library-description">${
      canImport
        ? "Add a design, its CAD and mesh files, or a print profile."
        : "Once a storage location is configured, you can add files from your device."
    }</p>
    ${projectLink(DISCOVER, "Go to Discover", { className: "projects-library-chip", returnKey: "empty-discover" })}
  </section>`;
}

export { ProjectsLibrary as element };
