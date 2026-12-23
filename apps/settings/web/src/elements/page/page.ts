import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { html, LitElement } from "lit";
import type { SettingsContext, SettingsSession } from "../../../../../../shared/web/src/settings";
import { SettingsVisit, type VisitContext } from "./visit";
import "./page.css";

class SettingsPage extends LitElement {
  static override properties = { settingsContext: { attribute: false } };
  declare settingsContext: SettingsContext | undefined;
  /** Defaults to the document runtime. A component harness may supply its isolated runtime. */
  runtime: BrowserRuntime | undefined;
  private visit: SettingsVisit | undefined;

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const context = this.settingsContext;
    if (!context?.session || context.session.access.role === "guest") {
      this.visit = undefined;
      return html`<p role="status">Sign in to open Settings.</p>`;
    }
    const session: SettingsSession = { ...context.session, access: context.session.access };
    return this.forSession({ ...context, session });
  }

  private forSession(context: VisitContext) {
    if (!this.visit || !sameSession(this.visit.context.session, context.session)) this.visit = new SettingsVisit();
    this.visit.context = context;
    return this.visit;
  }
}

function sameSession(previous: SettingsSession, next: SettingsSession) {
  const before = previous.access;
  const after = next.access;
  if (
    previous.epoch !== next.epoch ||
    before.profile !== after.profile ||
    before.version !== after.version ||
    before.role !== after.role
  )
    return false;
  if (before.role === "member" && after.role === "member") {
    return JSON.stringify(before.printer_ids) === JSON.stringify(after.printer_ids);
  }
  return true;
}

export { SettingsPage as element };
