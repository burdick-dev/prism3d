import { html } from "lit";
import { contribution } from "../../../../../contribution";
import "./connected-account.css";

export const element = contribution(
  () => html`<fieldset aria-label="Prusa Connect"><strong>Prusa Connect</strong></fieldset>`,
);
