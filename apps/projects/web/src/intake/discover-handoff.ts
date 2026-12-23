import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { html, nothing, type ReactiveController, type ReactiveControllerHost } from "lit";
import type { Library } from "../screen/library";
import { navigateProjects, projectAddress } from "../screen/navigation";
import { projectSource } from "../screen/project-presentation";
import { discoveryPreview, webUrl } from "../screen/web-url";
import { IntakeDialog } from "./dialog";
import { GroupedIntake } from "./grouped-intake";
import { type ListingResult, listingTitle } from "./listing";
import { alert, button, intakeClass } from "./ui";

type Draft = NonNullable<GroupedIntake["draft"]>;

export class DiscoverHandoff implements ReactiveController {
  private readonly dialog: IntakeDialog;
  private readonly intake: GroupedIntake;
  private readonly drafts = new Map<string, Draft>();
  private runtime: BrowserRuntime | undefined;
  private session: BrowserRuntime["session"] | undefined;
  private library: Library | undefined;
  private scope: string | undefined;
  private listing: ListingResult | undefined;
  private focusedReview = false;
  private dropDocument: Document | undefined;

  constructor(
    private readonly host: ReactiveControllerHost & HTMLElement,
    private readonly requestListing = openListing,
  ) {
    host.addController(this);
    this.dialog = new IntakeDialog(host);
    this.intake = new GroupedIntake(host);
  }

  use(runtime?: BrowserRuntime, library?: Library) {
    const scope = library?.importScope;
    if (this.identityChanged(runtime, scope)) this.reset();
    this.runtime = runtime;
    this.session = runtime?.session;
    this.library = library;
    if (scope) this.scope = scope;
    this.intake.use(this.listing && library?.storage_configured ? runtime : undefined, library);
  }

  private identityChanged(runtime?: BrowserRuntime, scope?: string) {
    if (runtime !== this.runtime || runtime?.session !== this.session) return true;
    return Boolean(scope && this.scope && scope !== this.scope);
  }

  action(result: ListingResult) {
    if (!this.library?.storage_configured || !webUrl(result.url)) return nothing;
    return html`<button type="button" class="project-open projects-discover-import-action" aria-haspopup="dialog" @click=${(event: MouseEvent) => this.open(event, result)}>
      ${this.drafts.has(result.url) ? "Resume import" : "Import this model"}
    </button>`;
  }

  render() {
    const result = this.listing;
    if (!result) return nothing;
    const source = projectSource(result.url);
    const review = this.intake.device.review;
    return this.dialog.render(
      `Import from ${source.name}`,
      html`
      ${review ? nothing : button("Cancel", this.dismiss, { secondary: true })}
      ${listing(result, source.name)}
      ${this.selection(result)}
    `,
      this.dismiss,
      this.intake.save.pending,
      Boolean(review),
    );
  }

  hostUpdated() {
    if (!this.listing) return;
    this.dialog.show();
    this.preventNavigation();
    const review = Boolean(this.intake.device.review);
    if (review && !this.focusedReview) this.host.querySelector<HTMLElement>(`#${this.intake.heading}`)?.focus();
    this.focusedReview = review;
  }

  hostDisconnected() {
    this.reset();
  }

  private selection(result: ListingResult) {
    const { library, runtime } = this;
    if (!library?.importScope || !runtime)
      return alert("no_scope", "Reload Library to check your profile before selecting files.");
    const { device, inbox } = this.intake;
    if (device.review)
      return this.intake.renderReview(device.review, {
        library,
        runtime,
        listing: result,
        saved: this.saved,
        cancel: this.dismiss,
      });
    const chooser = html`${device.render(result)}
      <p class=${intakeClass("hint")}>Nothing is sent until you choose Save to Library. Your local copy stays on your device.</p>`;
    return inbox.render(library.inboxes ?? [], (source) => device.inbox(source, result), device.reading, chooser);
  }

  private open(event: MouseEvent, result: ListingResult) {
    const url = webUrl(result.url);
    if (!url || this.listing || !this.library?.storage_configured) return;
    this.dialog.remember(event.currentTarget);
    this.listing = result;
    const draft = this.drafts.get(result.url);
    if (draft) this.intake.restore(draft);
    else {
      this.intake.begin(this.library.importScope);
      this.requestListing(this.host.ownerDocument.defaultView, url.href);
    }
    this.host.requestUpdate();
  }

  private saved = (id: string) => {
    this.close(true);
    navigateProjects(projectAddress(id), false, undefined, undefined, this.host.ownerDocument);
  };

  private dismiss = () => {
    if (this.intake.save.pending) return;
    const draft = this.intake.draft;
    const result = this.listing;
    if (draft && result) this.drafts.set(result.url, draft);
    this.close(true);
  };

  private close(restore: boolean) {
    if (this.listing && this.intake.draft === undefined) this.drafts.delete(this.listing.url);
    this.dialog.release(restore);
    this.releaseDrop();
    this.intake.clear();
    this.listing = undefined;
    this.focusedReview = false;
    this.host.requestUpdate();
  }

  private reset() {
    this.close(false);
    this.drafts.clear();
    this.scope = undefined;
  }

  private preventNavigation() {
    const page = this.host.ownerDocument;
    if (this.dropDocument === page) return;
    this.releaseDrop();
    this.dropDocument = page;
    page.addEventListener("dragover", preventDrop);
    page.addEventListener("drop", preventDrop);
  }

  private releaseDrop() {
    this.dropDocument?.removeEventListener("dragover", preventDrop);
    this.dropDocument?.removeEventListener("drop", preventDrop);
    this.dropDocument = undefined;
  }
}

function preventDrop(event: Event) {
  event.preventDefault();
}

function openListing(view: Window | null, url: string) {
  if (!view) return;
  // Ask in the click gesture; the ordinary link remains if a popup is blocked.
  const width = Math.round(view.innerWidth * 0.8);
  const height = Math.round(view.innerHeight * 0.8);
  const left = Math.round(view.screenX + (view.innerWidth - width) / 2);
  const top = Math.round(view.screenY + (view.innerHeight - height) / 2);
  const features = `noopener,noreferrer,popup,width=${width},height=${height},left=${left},top=${top}`;
  view.open(url, "_blank", view.innerWidth < 720 ? "noopener,noreferrer" : features);
}

function downloadStep(name: string) {
  if (name === "MakerWorld") return "Choose a print profile on MakerWorld or download the design files.";
  if (name === "Printables") return "Check the model’s files on Printables and download the ones you need.";
  return `Download the design from ${name}.`;
}

function listing(result: ListingResult, name: string) {
  const src = discoveryPreview(result.thumbnail_url);
  const href = webUrl(result.url)?.href;
  return html`<div class=${intakeClass("listing")}>
      ${src ? html`<img class=${intakeClass("preview")} src=${src} alt="" referrerpolicy="no-referrer" />` : nothing}
      <div><strong>${listingTitle(result)}</strong>${result.snippet ? html`<p>${result.snippet}</p>` : nothing}</div>
    </div>
    <div><p>${downloadStep(name)} Sign in there if needed, then return here.</p>
      ${href ? html`<a class=${intakeClass("listing-link")} href=${href} target="_blank" rel="noreferrer">Open ${name} <span aria-hidden="true">↗</span></a>` : nothing}
    </div>`;
}
