import { html, type LitElement, nothing } from "lit";
import { keyed } from "lit/directives/keyed.js";
import type { SearchResult } from "../../discover/data";
import { listingTitle } from "../../intake/listing";
import type { ImportAction } from "./gallery";
import { resultActions } from "./gallery";

interface Preview {
  readonly result: SearchResult;
  readonly provider: string;
  readonly community: string;
  readonly trigger: HTMLButtonElement;
  readonly scrollX: number;
  readonly scrollY: number;
  pictures: string[];
  index: number;
}

export class ModelDetails {
  private preview: Preview | undefined;

  constructor(
    private readonly host: LitElement,
    private readonly titleId: string,
  ) {}

  open(result: SearchResult, provider: string, community: string, trigger: HTMLButtonElement) {
    const viewport = this.host.ownerDocument.defaultView;
    this.preview = {
      result,
      provider,
      community,
      trigger,
      scrollX: viewport?.scrollX ?? 0,
      scrollY: viewport?.scrollY ?? 0,
      pictures: result.images ?? [],
      index: 0,
    };
    this.host.requestUpdate();
  }

  sync(visible: boolean) {
    const dialog = this.host.querySelector<HTMLDialogElement>(".discover-details");
    if (this.preview && visible && dialog && !dialog.open) {
      dialog.showModal();
      dialog.querySelector<HTMLElement>(".discover-details-title")?.focus();
    } else if (!visible) {
      dialog?.close();
    }
  }

  reset() {
    this.host.querySelector<HTMLDialogElement>(".discover-details")?.close();
    this.preview = undefined;
  }

  private close() {
    const preview = this.preview;
    this.reset();
    this.host.requestUpdate();
    if (!preview) return;
    const viewport = this.host.ownerDocument.defaultView;
    const { trigger, scrollX, scrollY } = preview;
    if (viewport && (viewport.scrollX !== scrollX || viewport.scrollY !== scrollY)) viewport.scrollTo(scrollX, scrollY);
    trigger.focus({ preventScroll: true });
  }

  render(action: ImportAction) {
    const preview = this.preview;
    if (!preview) return nothing;
    const { result, provider, community } = preview;
    const excerpt = result.details || result.snippet;
    return html`<dialog class="discover-details" aria-labelledby=${this.titleId}
      @cancel=${(event: Event) => {
        event.preventDefault();
        this.close();
      }}>
      <div class="discover-details-body">
        <header class="discover-details-header">
          <h2 class="discover-details-title" id=${this.titleId} tabindex="-1">Model details</h2>
          <button type="button" class="discover-chip" @click=${() => this.close()}>Close</button>
        </header>
        ${this.carousel(preview)}
        <p class="discover-label">${result.domain}</p>
        <h3 class="discover-details-listing">${listingTitle(result)}</h3>
        ${excerpt ? html`<p class="discover-excerpt">${excerpt}</p>` : nothing}
        ${resultActions(result, action, "details")}
        <footer class="discover-details-footer">Preview from ${provider} · Open on ${community} for the full listing</footer>
      </div>
    </dialog>`;
  }

  private carousel(preview: Preview) {
    const { result, pictures, index } = preview;
    const src = pictures[index];
    if (!src) return nothing;
    return html`<div>
      ${keyed(
        src,
        html`<img src=${src} alt=${result.title} class="discover-picture" referrerpolicy="no-referrer"
          @error=${() => this.discard(preview, src)}>`,
      )}
      ${pictures.length > 1 ? this.pictureControls(preview) : nothing}
    </div>`;
  }

  private pictureControls(preview: Preview) {
    const { pictures, index } = preview;
    return html`<div class="discover-picture-controls">
      <button type="button" class="discover-chip" aria-disabled=${index === 0} @click=${() => this.move(preview, -1)}>
        <span aria-hidden="true">‹</span> Previous
      </button>
      <span class="discover-picture-dots" aria-hidden="true">
        ${pictures.map((_, dot) => html`<span class="discover-picture-dot" ?data-active=${dot === index}></span>`)}
      </span>
      <span role="status" aria-label="Picture position">${index + 1} of ${pictures.length}</span>
      <button type="button" class="discover-chip" aria-disabled=${index === pictures.length - 1} @click=${() =>
        this.move(preview, 1)}>
        Next <span aria-hidden="true">›</span>
      </button>
    </div>`;
  }

  private move(preview: Preview, direction: -1 | 1) {
    const next = preview.index + direction;
    if (next < 0 || next >= preview.pictures.length) return;
    preview.index = next;
    this.host.requestUpdate();
  }

  private discard(preview: Preview, src: string) {
    if (preview !== this.preview || preview.pictures[preview.index] !== src) return;
    const controls = this.host.querySelector(".discover-picture-controls");
    if (preview.pictures.length === 2 && controls?.contains(this.host.ownerDocument.activeElement)) {
      this.host.querySelector<HTMLElement>(".discover-details-title")?.focus({ preventScroll: true });
    }
    preview.pictures = preview.pictures.filter((picture) => picture !== src);
    preview.index = Math.max(0, Math.min(preview.index, preview.pictures.length - 1));
    this.host.requestUpdate();
  }
}
