import { type BrowserRuntime, type ReadValue, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { GroupedIntake } from "../../intake/grouped-intake";
import { ManualImport } from "../../intake/manual-import";
import { RevisionCopy } from "../../intake/revision-start";
import { alert, button, intakeClass, intakeId, readFeedback } from "../../intake/ui";
import { type Library, LibraryReadError, libraryResource } from "../../screen/library";
import {
  DISCOVER,
  type ImportContext,
  LIBRARY,
  navigateProjects,
  projectAddress,
  projectLink,
  signInHref,
  WORKSPACE,
} from "../../screen/navigation";
import { projectsIngress } from "../../screen/owner";
import "./import-project.css";

class ImportProject extends LitElement {
  static override properties = {
    arrived: { type: Boolean },
    context: { attribute: false },
    runtime: { attribute: false },
  };
  declare arrived: boolean;
  declare context: ImportContext | undefined;
  declare runtime: BrowserRuntime | undefined;
  private readonly library = new ResourceController<Library>(this);
  private readonly heading = intakeId("heading");
  private readonly grouped = new GroupedIntake(this);
  private readonly manual = new ManualImport(this);
  private readonly copy = new RevisionCopy(this);
  private activeRuntime: BrowserRuntime | undefined;
  private session: BrowserRuntime["session"] = null;
  private copying = false;
  private copyTrigger: HTMLElement | undefined;
  private focused = "";
  private announcedScope: string | undefined;

  constructor() {
    super();
    this.arrived = false;
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate() {
    const runtime = this.runtime ?? runtimeFor(this.ownerDocument);
    if (runtime !== this.activeRuntime) {
      this.activeRuntime = runtime;
      this.library.use(runtime, libraryResource());
    }
    if (this.session !== runtime.session) {
      this.session = runtime.session;
      this.reset();
    }
    const library = this.current;
    const active = library?.storage_configured ? runtime : undefined;
    this.grouped.use(!this.listing && !this.copying ? active : undefined, library);
    this.manual.use(this.listing ? active : undefined, library);
    this.copy.use(this.copying ? active : undefined);
  }

  protected override updated() {
    const scope = this.current?.importScope;
    if (scope && scope !== this.announcedScope) {
      this.announcedScope = scope;
      this.dispatchEvent(new CustomEvent("projects-scope", { bubbles: true, detail: scope }));
    }
    const mode = this.mode;
    if (mode === this.focused) return;
    this.focused = mode;
    if (!this.arrived && (mode === "local" || mode === "manual")) return;
    const id = mode === "review" ? this.grouped.heading : this.heading;
    this.querySelector<HTMLElement>(`#${id}`)?.focus({ preventScroll: true });
  }

  override disconnectedCallback() {
    this.reset();
    super.disconnectedCallback();
  }

  private get current() {
    const read = this.library.value;
    return read?.status === "ready" ? read.data : undefined;
  }

  private get listing() {
    return new URLSearchParams(this.ownerDocument.location.search).get("source") === "listing";
  }

  private get mode() {
    if (this.listing) return "manual";
    if (this.copying) return "revision";
    return this.grouped.device.review ? "review" : "local";
  }

  private reset() {
    this.grouped.clear();
    this.copy.clear();
    this.manual.clear();
    this.copying = false;
    this.copyTrigger = undefined;
    this.focused = "";
  }

  protected override render() {
    return this.content();
  }

  private content() {
    if (needsSignIn(this.library.value)) {
      return html`${alert("sign_in", "Library requires sign-in. Sign in again to continue.")}
        ${
          projectsIngress(this.ownerDocument)
            ? nothing
            : html`<a class=${intakeClass("button")} href=${signInHref(this.ownerDocument)}>Sign in</a>`
        }`;
    }
    const library = this.current;
    const runtime = this.activeRuntime;
    if (!library?.storage_configured || !runtime) return this.storageFeedback(library);
    return this.importForm(library, runtime);
  }

  private importForm(library: Library, runtime: BrowserRuntime) {
    const options = { library, runtime, saved: this.saved, cancel: this.cancel };
    if (this.listing)
      return html`${heading(this.heading, "Import 3MF")}${this.manual.render({ ...options, results: this.context?.results })}`;
    if (this.copying)
      return html`${heading(this.heading, "From a saved revision")}${this.copy.render({ ...options, cancel: this.cancelCopy })}`;
    const review = this.grouped.device.review;
    if (review) return this.grouped.renderReview(review, options);
    return html`${heading(this.heading, "Add to Library")}${this.chooser(library)}`;
  }

  private storageFeedback(library?: Library) {
    return html`${heading(this.heading, this.listing ? "Import 3MF" : "Add to Library")}
      ${readFeedback(this.library.value, "Checking storage locations…", "Could not check if storage is configured.", () => this.library.retry())}
      ${
        library?.storage_configured === false
          ? html`<p class=${`banner ${intakeClass("alert")}`} role="alert" data-error="no_storage_location">
        Add a storage location in Settings → Library to enable imports.
        <a href="https://github.com/burdick-dev/prism3d/blob/main/docs/guides/projects-library.md" target="_blank" rel="noreferrer">Set up Library</a>
      </p>`
          : nothing
      }
      ${button("Cancel", this.cancel, { secondary: true })}`;
  }

  private chooser(library: Library) {
    const { device, inbox } = this.grouped;
    const scope = library.importScope;
    if (scope) this.grouped.begin(scope);
    const canCopy = scope && library.projects.some(({ can_move }) => can_move);
    return html`<div class=${intakeClass("grid")}>
      <section class=${`card ${intakeClass("panel")}`}>
        <p class=${intakeClass("label")}>From this device</p>
        <h3>Drop files to add them</h3>
        <p>Nothing is sent until you choose Save to Library on the next screen.</p>
        ${scope ? device.render() : alert("no_scope", "Reload Library to check your profile before choosing files.")}
        <p>Native CAD, STEP, IGES, STL, OBJ, PLY and 3MF</p>
        ${
          canCopy
            ? html`<button class=${intakeClass("link")} type="button" aria-label="From a saved revision"
          ?disabled=${device.reading} @click=${(event: MouseEvent) => this.startCopy(event, scope)}>
          From a saved revision <small>Start a project or a new model from a file already in Library.</small>
        </button>`
            : nothing
        }
        ${projectLink(
          `${WORKSPACE}?new=link`,
          html`Save a link only <small>Keep the address in My Designs without copying the file.</small>`,
          { className: intakeClass("link") },
        )}
        <div>${button("Back to Library", this.cancel)}</div>
      </section>
      <aside class=${`card ${intakeClass("panel")}`}>
        <p class=${intakeClass("label")}>Details</p><h3>Other places to get files</h3>
        <p>Already downloaded a design? Drop it here and add the original listing and credit during review.</p>
        ${projectLink(
          DISCOVER,
          html`Community downloads <small>Find a design and download it on the original site.</small>`,
          { className: intakeClass("link") },
        )}
        ${scope ? inbox.render(library.inboxes ?? [], (source) => device.inbox(source), device.reading) : nothing}
      </aside>
    </div>`;
  }

  private startCopy(event: MouseEvent, scope: string) {
    this.copyTrigger = event.currentTarget instanceof HTMLElement ? event.currentTarget : undefined;
    this.copy.begin(scope);
    this.copying = true;
    this.requestUpdate();
  }

  private cancelCopy = () => {
    this.copy.clear();
    this.copying = false;
    // The chooser was replaced on entry, so find the equivalent new control.
    void this.updateComplete.then(() => {
      const trigger = this.copyTrigger;
      const target = trigger?.isConnected
        ? trigger
        : this.querySelector<HTMLElement>('button[aria-label="From a saved revision"]');
      target?.focus({ preventScroll: true });
    });
  };

  private saved = (id: string) => navigateProjects(projectAddress(id), true, undefined, undefined, this.ownerDocument);
  private cancel = () => navigateProjects(LIBRARY, true, undefined, undefined, this.ownerDocument);
}

function heading(id: string, title: string) {
  return html`<h2 id=${id} class=${intakeClass("heading")} tabindex="-1">${title}</h2>`;
}

function needsSignIn(value?: ReadValue<Library>) {
  if (value?.status === "signed-out") return true;
  return value?.status === "failed" && value.error instanceof LibraryReadError && value.error.status === 401;
}

export { ImportProject as element };
