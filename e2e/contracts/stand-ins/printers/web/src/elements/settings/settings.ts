import { html, nothing } from "lit";
import { contribution, settingsLink } from "../../../../../contribution";
import "./settings.css";

export const element = contribution(
  (settings) => html`
  <h2>Fleet display</h2>
  ${
    settings.session.access.role === "admin"
      ? settingsLink(settings, "/settings?category=printers&view=overlays", "Open streaming overlays")
      : nothing
  }
`,
);
