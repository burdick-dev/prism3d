import { html, nothing } from "lit";
import { projectSource } from "../screen/project-presentation";
import type { Attribution } from "./file-api";

const fields = [
  ["creator", "Creator"],
  ["profile_author", "Profile author"],
  ["license", "License"],
  ["license_url", "License URL"],
  ["source_url", "Source"],
] as const;

function claim(value: string | null | undefined) {
  return html`<td><bdi>${value?.trim() || "Unknown"}</bdi></td>`;
}

function creditRecord({ method, acquired_at, user, embedded }: Attribution, prefix: string) {
  const source = projectSource(user.source_url ?? null);
  return html`
    <p>Acquired: <bdi>${method}</bdi> · <time datetime=${acquired_at}>${acquired_at}</time></p>
    ${embedded.profile_title ? html`<p>Embedded profile: ${embedded.profile_title}</p>` : nothing}
    <table class=${`${prefix}-credit-table`}>
      <thead><tr><th scope="col">Attribution</th><th scope="col">User supplied</th><th scope="col">Embedded</th></tr></thead>
      <tbody>${fields.map(([key, title]) => html`<tr><th scope="row">${title}</th>${claim(user[key])}${claim(embedded[key])}</tr>`)}</tbody>
    </table>
    ${
      source.href
        ? html`<p><a class="library-text-link" href=${source.href} target="_blank" rel="noreferrer">
      Open listing on ${source.name} <span aria-hidden="true">↗</span></a> to check for updates, credit the creator or post a make.</p>`
        : nothing
    }`;
}

export function revisionCredit(
  attribution: Attribution | undefined,
  label: string,
  prefix = "projects-project-detail",
) {
  if (!attribution) return html`<p class=${`${prefix}-meta`}>Attribution unknown</p>`;
  const sources = attribution.source_credits;
  return html`<details class=${`${prefix}-credit`} aria-label=${`Credit for ${label}`}>
    <summary aria-label=${`Attribution for ${label}`}>Attribution</summary>
    ${creditRecord(attribution, prefix)}
    ${sources?.length ? html`<details><summary>Source credits (${sources.length})</summary>${sources.map((source) => creditRecord(source, prefix))}</details>` : nothing}
  </details>`;
}
