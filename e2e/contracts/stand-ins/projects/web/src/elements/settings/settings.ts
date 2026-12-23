import { html } from "lit";
import { contribution, settingsLink } from "../../../../../contribution";
import "./settings.css";

export const element = contribution(
  (settings) => html`<h2>Project configuration</h2>
  ${settingsLink(settings, "/settings?category=general#connected-accounts", "Manage connected accounts")}`,
);
