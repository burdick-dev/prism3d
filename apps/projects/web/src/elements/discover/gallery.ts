import { html, nothing, type TemplateResult } from "lit";
import { keyed } from "lit/directives/keyed.js";
import type { SearchResult } from "../../discover/data";
import { listingTitle } from "../../intake/listing";
import { projectLink, WORKSPACE } from "../../screen/navigation";

export type ImportAction = (result: SearchResult) => TemplateResult | typeof nothing;

export function resultCard(
  result: SearchResult,
  titleId: string,
  action: ImportAction,
  preview: (trigger: HTMLButtonElement) => void,
) {
  return html`<article class="discover-card" aria-labelledby=${titleId}>
    <div class="discover-card-main">
      ${thumbnail(result.thumbnail_url)}
      <p class="discover-label">${sourceLabel(result)}</p>
      <h3 class="discover-card-title" id=${titleId}>
        <button class="discover-card-preview" type="button" aria-haspopup="dialog" @click=${(event: MouseEvent) => {
          if (event.currentTarget instanceof HTMLButtonElement) preview(event.currentTarget);
        }}>${listingTitle(result)}</button>
      </h3>
      ${result.snippet ? html`<p class="discover-snippet">${result.snippet}</p>` : nothing}
    </div>
    ${resultActions(result, action, "card")}
  </article>`;
}

function sourceLabel({ domain, engine_count = 1 }: SearchResult) {
  return engine_count > 1 ? `${domain} · Found by ${engine_count} engines` : domain;
}

function thumbnail(src?: string) {
  if (!src) return nothing;
  return keyed(
    src,
    html`<img class="discover-thumbnail" src=${src} alt="" width="96" height="96" loading="lazy" decoding="async"
      referrerpolicy="no-referrer" @error=${(event: Event) => {
        // Leave even a failed node under Lit's ownership so a later search can reuse the card safely.
        if (event.currentTarget instanceof HTMLImageElement) event.currentTarget.hidden = true;
      }}>`,
  );
}

export function resultActions(result: SearchResult, importAction: ImportAction, surface: "card" | "details") {
  const { title, url } = result;
  const action = importAction(result);
  return html`<div class="discover-actions">
    ${action}
    <a class=${action === nothing ? "discover-primary" : "discover-chip"} href=${url} target="_blank" rel="noopener noreferrer">
      Open on site <span aria-hidden="true">↗</span>
    </a>
    ${copyLink(url)}
    ${projectLink(`${WORKSPACE}?new=link`, "Save a link only", {
      className: "discover-chip",
      importContext: { bookmark: { title, url } },
      returnKey: `discover-${surface}:${url}`,
    })}
  </div>`;
}

function copyLink(url: string) {
  return keyed(
    url,
    html`<button type="button" class="discover-chip" @click=${(event: MouseEvent) => {
      const target = event.currentTarget;
      if (target instanceof HTMLButtonElement) void copySource(target, url);
    }}>Copy source link</button><p class="discover-copy-status" role="status" aria-label="Copy source link status"></p>`,
  );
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
