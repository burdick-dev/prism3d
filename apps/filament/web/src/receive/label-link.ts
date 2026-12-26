import { html } from "lit";
import { spoolLabel } from "../add-spool/label";

export const labelLink = (code: string) =>
  html`<a class="link-chip" href=${spoolLabel(code)} target="_blank" rel="noreferrer">Label for ${code}</a>`;
