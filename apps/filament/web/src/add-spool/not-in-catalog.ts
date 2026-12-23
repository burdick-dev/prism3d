import { html } from "lit";
import { stockChange } from "../frame";
import { link } from "../link";
import { ADD_SPOOL } from "./address";

export const notInCatalog = () =>
  stockChange(
    html`<p class="not-in-catalog">Not in the catalog? ${link(`${ADD_SPOOL}?custom`, "Add a custom spool")}</p>`,
  );
