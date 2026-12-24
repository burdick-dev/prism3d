import { html, nothing } from "lit";
import type { FromType } from "./typed";

const host = (url: string) => URL.parse(url)?.hostname.replace(/^www\./, "") ?? url;

export const typeSource = (from: FromType, scope: string) =>
  html`${from.part ? `${from.part}: ` : ""}${from.text}${
    from.url
      ? html` · <a class=${`${scope}-source-link`}
    href=${from.url} rel="noreferrer" target="_blank">${host(from.url)} ↗</a>`
      : nothing
  }`;
