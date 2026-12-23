import { html, nothing } from "lit";
import { contribution, settingsLink } from "../../../../../contribution";
import "./streaming-overlays.css";

export const element = contribution((settings) =>
  settings.session.access.role === "admin"
    ? html`<h1>Streaming overlays</h1>${settingsLink(settings, "/settings?category=printers", "Printers")}`
    : nothing,
);
