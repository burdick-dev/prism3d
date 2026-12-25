import { html } from "lit";
import { helpHref } from "../../reader/publication";
import type { Group } from "./catalog";

// Leave some context on either side of a body match without reproducing a whole article.
const EXCERPT_LENGTH = 110;
const LEADING_CONTEXT = 35;

function excerpt(text: string, match: number) {
  const start = Math.max(match - LEADING_CONTEXT, 0);
  const end = start + EXCERPT_LENGTH;
  return `${start ? "…" : ""}${text.slice(start, end)}${text.length > end ? "…" : ""}`;
}

export function search(groups: readonly Group[], query: string) {
  const term = query.toLowerCase();
  return groups
    .flatMap((group) =>
      group.pages.flatMap(({ title, text, id }) => {
        const inTitle = title.toLowerCase().includes(term);
        const match = text.toLowerCase().indexOf(term);
        if (!inTitle && match < 0) return [];
        return [{ title, id, group: group.source.label, inTitle, text: excerpt(text, match) }];
      }),
    )
    .sort((a, b) => Number(b.inTitle) - Number(a.inTitle));
}

export function results(groups: readonly Group[], query: string) {
  const found = search(groups, query);
  const summary = found.length ? `${found.length} ${found.length === 1 ? "result" : "results"}` : "No results";
  return html`<div class="help-page-results">
    <p class="help-page-message" role="status">${summary} for “${query}”</p>
    ${found.map(
      ({ title, id, group, text }) => html`
      <a class="help-page-result" href=${helpHref(id)} aria-label=${`${title} · ${group}`}>
        <span class="help-page-label">${group}</span>
        <strong class="help-page-match">${title}</strong>
        <span class="help-page-message">${text}</span>
      </a>`,
    )}
    ${groups.filter((group) => group.index.value?.status === "failed").map((group) => group.state())}
  </div>`;
}
