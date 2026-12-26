import { type BrowserRuntime, ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { type LibraryResult, libraryAnswer, libraryResource, publicHref } from "./api";
import { ClipBrowser } from "./browser";
import { CaptureSettings } from "./capture-settings";
import { banner, button, heading, syncSelects } from "./controls";
import { DialogFocus } from "./dialogs";
import { focusTarget, identifyFocus } from "./focus";
import { activeLibrary } from "./library";
import { LibraryPoll } from "./poll";
import { VideoSources } from "./video-sources";
import "./timelapses.css";
import "./player.css";

type Workspace =
  | { readonly view: "settings"; readonly session: Session | null; readonly settings: CaptureSettings }
  | { readonly view: "gallery"; readonly session: Session | null; readonly browser: ClipBrowser };

let sequence = 0;

class PrintersTimelapses extends LitElement {
  static override properties = { view: { type: String } };
  declare view: string | null;

  private readonly idPrefix = `timelapses-${++sequence}`;
  private readonly resource = new ResourceController<LibraryResult>(this);
  private readonly poll = new LibraryPoll(this, () => this.resource.retry());
  private readonly modal = new DialogFocus(this, () => this.focusPage());

  constructor() {
    super();
    new VideoSources(this);
  }
  private workspace: Workspace | undefined;
  private focusPending = false;
  private focusAnchor: ReturnType<typeof identifyFocus>;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.resource.use(runtimeFor(this.ownerDocument), libraryResource);
  }

  override disconnectedCallback() {
    this.clearWorkspace();
    super.disconnectedCallback();
  }

  private clearWorkspace() {
    if (this.workspace?.view === "gallery") this.workspace.browser.reset();
    this.workspace = undefined;
  }

  private focusRoute() {
    this.focusPending = true;
    this.requestUpdate();
  }

  protected override willUpdate() {
    const current = this.ownerDocument.activeElement;
    this.focusAnchor = this.contains(current) ? identifyFocus(current) : undefined;
    const runtime = runtimeFor(this.ownerDocument);
    const view = this.view === "settings" ? "settings" : "gallery";
    const session = runtime.session;
    const answer = libraryAnswer(this.resource.value);
    const library = answer?.status === "available" ? answer.library : undefined;
    const canPoll =
      session?.access.role === "admin" &&
      runtime.apiBase("printers") &&
      answer?.status !== "signed-out" &&
      answer?.status !== "forbidden";
    this.poll.use(canPoll ? (activeLibrary(library) ? 2_000 : 15_000) : undefined);
    if (!library) {
      this.leaveView();
      return;
    }
    if (this.workspace?.view !== view || this.workspace.session !== session) {
      this.leaveView();
      this.workspace = this.openView(runtime, view);
    }
    if (this.workspace.view === "settings") this.workspace.settings.reconcile(library.printers);
    else this.workspace.browser.reconcile(library);
  }

  private leaveView() {
    if (this.workspace && this.contains(this.ownerDocument.activeElement)) this.focusPending = true;
    this.clearWorkspace();
  }

  private openView(runtime: BrowserRuntime, view: Workspace["view"]): Workspace {
    const session = runtime.session;
    const context = { runtime, session, redraw: () => this.requestUpdate() };
    if (view === "settings") {
      const settings: CaptureSettings = new CaptureSettings(
        context,
        () =>
          this.isConnected &&
          runtime.session === session &&
          this.workspace?.view === "settings" &&
          this.workspace.settings === settings,
      );
      return { view, session, settings };
    }
    const browser = new ClipBrowser(
      context,
      this.modal,
      () => this.focusRoute(),
      () => this.resource.retry(),
    );
    return { view, session, browser };
  }

  protected override updated() {
    syncSelects(this);
    const anchor = this.focusAnchor;
    this.focusAnchor = undefined;
    if (this.focusPending) {
      this.focusPending = false;
      this.focusPage();
    } else if (anchor && !this.modal.active) {
      const target = focusTarget(this, anchor);
      if (!target) this.focusPage();
      else if (this.ownerDocument.activeElement !== target) target.focus();
    }
  }

  private focusPage() {
    this.querySelector<HTMLElement>(".printers-timelapses-page")?.focus();
  }

  private status() {
    const read = this.resource.value;
    const answer = libraryAnswer(read);
    if (read?.status === "signed-out" || answer?.status === "signed-out") {
      return banner("Sign in to view timelapses.", "signed_out");
    }
    if (answer?.status === "forbidden") return banner("You do not have access to timelapses.", "forbidden");
    if (read?.status === "not-installed") return banner("Printers is not installed.", "not_installed");
    if (read?.status === "failed") {
      if (this.workspace?.view === "settings" && this.workspace.settings.checking) return nothing;
      return banner(
        answer ? "Could not load timelapses. Showing the last available information." : "Could not load timelapses.",
        "load_failed",
        button("Reload", () => this.resource.retry(), { kind: "secondary" }),
      );
    }
    return !read || read.status === "loading"
      ? html`<p class="printers-timelapses-muted" role="status" data-result="loading">Loading timelapses…</p>`
      : nothing;
  }

  protected override render() {
    const runtime = runtimeFor(this.ownerDocument);
    const answer = libraryAnswer(this.resource.value);
    const library = answer?.status === "available" ? answer.library : undefined;
    const apiBase = runtime.apiBase("printers");
    return html`<div class="printers-timelapses-page" tabindex="-1">
      ${
        this.view === "settings"
          ? html`<a class="link-chip printers-timelapses-back" aria-label="Timelapses" href=${publicHref(runtime, "/timelapses")}>← Timelapses</a>
              ${heading("Capture settings")}`
          : nothing
      }
      ${this.status()}
      ${
        library && this.workspace
          ? this.workspace.view === "settings"
            ? this.workspace.settings.render(library.printers, this.resource.value?.status === "failed")
            : apiBase && this.workspace.browser.render(library, apiBase, `${this.idPrefix}-dialog`)
          : nothing
      }
    </div>`;
  }
}

export { PrintersTimelapses as element };
