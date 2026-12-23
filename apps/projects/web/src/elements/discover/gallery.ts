import { html, nothing, type TemplateResult } from "lit";
import type { SearchResult } from "../../discover/data";
import { listingTitle } from "../../intake/listing";
import { projectLink, WORKSPACE } from "../../screen/navigation";

export type ImportAction = (result: SearchResult) => TemplateResult | typeof nothing;

type Card = {
  result: SearchResult;
  titleId: string;
  action: ImportAction;
  thumbnail: string | undefined;
  thumbnailFailed: (src: string) => void;
  preview: (trigger: HTMLButtonElement) => void;
};

export function resultCard({ result, titleId, action, thumbnail, thumbnailFailed, preview }: Card) {
  return html`<article class="projects-discover-view-card" aria-labelledby=${titleId}>
    <div class="projects-discover-view-card-main">
      ${previewImage(thumbnail, thumbnailFailed)}
      <p class="projects-discover-view-label">${sourceLabel(result)}</p>
      <h3 class="projects-discover-view-card-title" id=${titleId}>
        <button class="projects-discover-view-card-preview" type="button" aria-haspopup="dialog" @click=${(
          event: MouseEvent,
        ) => {
          if (event.currentTarget instanceof HTMLButtonElement) preview(event.currentTarget);
        }}>${listingTitle(result)}</button>
      </h3>
      ${result.snippet ? html`<p class="projects-discover-view-snippet">${result.snippet}</p>` : nothing}
    </div>
    ${resultActions(result, action, "card")}
  </article>`;
}

function sourceLabel({ domain, engine_count = 1 }: SearchResult) {
  return engine_count > 1 ? `${domain} · Found by ${engine_count} engines` : domain;
}

function previewImage(src: string | undefined, failed: (src: string) => void) {
  if (!src) return nothing;
  return html`<img class="projects-discover-view-thumbnail" src=${src} alt="" width="96" height="96" loading="lazy" decoding="async"
      referrerpolicy="no-referrer" @error=${() => failed(src)}>`;
}

export function resultActions(result: SearchResult, importAction: ImportAction, surface: "card" | "details") {
  const { title, url } = result;
  const action = importAction(result);
  return html`<div class="projects-discover-view-actions">
    ${action}
    <a class=${
      action === nothing ? "projects-discover-view-primary" : "projects-discover-view-chip"
    } href=${url} target="_blank" rel="noopener noreferrer">
      Open on site <span aria-hidden="true">↗</span>
    </a>
    ${copyLink(url)}
    ${projectLink(`${WORKSPACE}?new=link`, "Save a link only", {
      className: "projects-discover-view-chip",
      importContext: { bookmark: { title, url } },
      returnKey: `discover-${surface}:${url}`,
    })}
  </div>`;
}

function copyLink(url: string) {
  return html`<button type="button" class="projects-discover-view-chip" @click=${(event: MouseEvent) => {
    const target = event.currentTarget;
    if (target instanceof HTMLButtonElement) void copySource(target, url);
  }}>Copy source link</button><p class="projects-discover-view-copy-status" role="status" aria-label="Copy source link status"></p>`;
}

async function copySource(trigger: HTMLButtonElement, url: string) {
  const status = trigger.nextElementSibling;
  if (!(status instanceof HTMLElement)) return;
  const feedback = await copyFeedback(() => navigator.clipboard.writeText(url));
  status.dataset["state"] = feedback.state;
  status.textContent = feedback.message;
}

export async function copyFeedback(copy: () => Promise<void>) {
  try {
    await copy();
    return { state: "copied", message: "Source link copied." };
  } catch {
    return { state: "copy_failed", message: "Could not copy the source link." };
  }
}
