import { type BrowserRuntime, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { tailnetChanged } from "../../settings/spoolman";
import { ClientCard } from "./clients";
import { syncDialogs } from "./confirm";
import { InvoiceCard } from "./invoice";
import { SpoolmanCard } from "./spoolman";
import "./settings.css";

class FilamentSettings extends LitElement {
  static override properties = {
    settings: { attribute: false },
    runtime: { attribute: false },
  };

  declare settings: SectionContext | undefined;
  declare runtime: BrowserRuntime | undefined;
  private readonly clients = new ClientCard(this);
  private readonly spoolman = new SpoolmanCard(this);
  private readonly invoice = new InvoiceCard(this);
  private identity: string | undefined;
  private boundRuntime: BrowserRuntime | undefined;
  private reported: boolean | undefined;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.ownerDocument.defaultView?.addEventListener(tailnetChanged, this.refreshTailnet);
  }

  override disconnectedCallback() {
    this.ownerDocument.defaultView?.removeEventListener(tailnetChanged, this.refreshTailnet);
    syncDialogs(this, false);
    this.identity = undefined;
    super.disconnectedCallback();
  }

  private readonly refreshTailnet = () => {
    this.spoolman.refreshTailnet();
  };

  protected override willUpdate() {
    const settings = this.settings;
    const identity = identityOf(settings?.session);
    const candidate = settings ? (this.runtime ?? runtimeFor(this.ownerDocument)) : undefined;
    const runtime = identity === identityOf(candidate?.session) ? candidate : undefined;
    const replaced = identity !== this.identity || runtime !== this.boundRuntime;
    if (replaced) {
      this.identity = identity;
      this.boundRuntime = runtime;
      this.reported = undefined;
    }
    const visible = settings?.visible ?? false;
    if (replaced || !visible) syncDialogs(this, false);
    this.hidden = !visible;
    this.clients.configure(runtime, settings, replaced);
    this.spoolman.configure(runtime, settings, replaced);
    this.invoice.configure(runtime, settings, replaced);
  }

  protected override updated() {
    const settings = this.settings;
    if (!settings) return;
    syncDialogs(this, settings.visible);
    const available = Boolean(this.clients.available || this.spoolman.available || this.invoice.available);
    if (available !== this.reported) {
      this.reported = available;
      settings.reportAvailable(available);
    }
  }

  protected override render() {
    const settings = this.settings;
    if (!settings) return nothing;
    const invoice = this.invoice.render();
    return html`<div class="settings-page-columns filament-settings-columns">
      ${settings.standaloneFilament ? invoice : nothing}
      ${this.clients.render()}
      ${this.spoolman.render()}
      ${settings.standaloneFilament ? nothing : invoice}
    </div>`;
  }
}

function identityOf(session: Session | null | undefined) {
  if (session && session.access.role !== "guest") {
    const {
      access: { profile, role, version },
      epoch,
    } = session;
    return JSON.stringify([epoch, profile, role, version]);
  }
  return undefined;
}

export { FilamentSettings as element };
