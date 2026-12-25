import { type ReadValue, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { learnMore } from "../../../../../../shared/web/src/help/controls";
import { tailnetChanged } from "../../../../../../shared/web/src/settings";
import { settingsHelp } from "../../../manifest.json";
import { Confirmation } from "../people/confirmation";
import { LocalSettingsSection, type SectionSession, signIn } from "../sign-in/session";
import {
  type Connection,
  changeProxies,
  changeTailscale,
  type Proxies,
  type ProxyChange,
  proxies,
  type TokenChange,
  tailscale,
  unconfirmed,
} from "./network-data";
import { type Asking, type Editor, failedWith, proxiesPanel, questionView, tailscalePanel } from "./section-view";

const closed = (): Editor => ({ mode: "closed", busy: false });
const unchanged = { code: "not_saved", message: "Nothing was changed. Try again." };

export class SettingsNetwork extends LocalSettingsSection {
  private readonly proxies = new ResourceController<Proxies>(this);
  private readonly tailscale = new ResourceController<Connection | null>(this);
  private readonly tailnetStatus: typeof tailscale = {
    ...tailscale,
    read: async (context) => {
      const status = await tailscale.read(context);
      context.signal.throwIfAborted();
      this.ownerDocument.defaultView?.dispatchEvent(new Event(tailnetChanged));
      return status;
    },
  };
  private readonly confirm = new Confirmation(this);
  private lease: SectionSession | undefined;
  private lastAvailability: boolean | undefined;
  private proxy = closed();
  private token = closed();
  private asking: Asking | undefined;
  private copyNotice = "";

  protected override willUpdate() {
    const installed = this.settings?.installed.some(({ id }) => id === "filament");
    const lease = installed ? this.sectionSession(true) : undefined;
    if (lease?.session === this.lease?.session) return;
    this.reset();
    this.lease = lease;
    this.proxies.use(lease?.runtime, lease ? proxies : undefined);
    this.tailscale.use(lease?.runtime, lease ? this.tailnetStatus : undefined);
  }

  protected override updated() {
    const available = this.available;
    if (this.settings && available !== this.lastAvailability) {
      this.lastAvailability = available;
      this.settings.reportAvailable(available);
    }
    if (this.settings && this.lease && this.expired) {
      this.confirm.dismiss();
      signIn(this.ownerDocument, this.settings);
    }
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.reset();
    this.proxies.use(undefined, undefined);
    this.tailscale.use(undefined, undefined);
  }

  private reset() {
    this.lease = undefined;
    this.lastAvailability = undefined;
    this.proxy = closed();
    this.token = closed();
    this.copyNotice = "";
    this.asking = undefined;
    this.confirm.dismiss();
  }

  private get product() {
    return this.settings?.standaloneFilament ? "Filament" : "Prism3D";
  }
  private get expired() {
    return failedWith(this.proxies.value, 401) || failedWith(this.tailscale.value, 401);
  }
  private get available() {
    return Boolean(
      this.lease && !this.expired && (!this.omitted(this.proxies.value) || !this.omitted(this.tailscale.value)),
    );
  }

  private omitted(value: ReadValue<unknown> | undefined) {
    return value?.status === "not-installed" || (!this.settings?.standaloneFilament && failedWith(value, 404));
  }

  private closeQuestion = () => {
    this.confirm.dismiss();
    this.asking = undefined;
    this.proxy.notice = undefined;
    this.requestUpdate();
  };

  private question(event: Event, asking: Asking) {
    this.confirm.ask(event);
    this.asking = asking;
    this.proxy.notice = undefined;
    this.requestUpdate();
  }

  private async copy(address: string) {
    const lease = this.lease;
    let notice: string;
    try {
      await navigator.clipboard.writeText(address);
      notice = "Address seen copied.";
    } catch {
      notice = "Could not copy the address seen. Select it and copy it instead.";
    }
    if (lease !== this.lease || !this.isCurrent(lease)) return;
    this.copyNotice = notice;
    this.requestUpdate();
  }

  private async writeProxy(input: ProxyChange) {
    const lease = this.begin(this.proxy);
    if (!lease) return;
    const result = await lease.runtime.mutate(changeProxies, input).catch(() => undefined);
    if (!this.finish(this.proxy, lease, result?.kind)) return;
    if (result?.kind === "done" && input.kind !== "add") this.closeQuestion();
    else if (input.kind === "add" && (result?.kind === "done" || result?.kind === "unconfirmed"))
      this.proxy.mode = "closed";
    else if (result?.kind === "refused" && input.kind === "add") this.proxy.problem = result.notice;
    else if (result?.kind === "refused") this.proxy.notice = result.notice;
  }

  private async writeToken(input: TokenChange) {
    const lease = this.begin(this.token);
    if (!lease) return;
    const result = await lease.runtime.mutate(changeTailscale, input).catch(() => undefined);
    if (!this.finish(this.token, lease, result?.kind)) return;
    if (input.kind === "save" && (result?.kind === "saved" || result?.kind === "unconfirmed"))
      this.token.mode = "closed";
    else if (result?.kind === "refused" && input.kind === "save") this.token.problem = result.notice;
    else if (result?.kind === "refused") this.token.notice = result.notice;
  }

  private begin(editor: Editor) {
    const lease = this.lease;
    if (editor.busy || this.expired || !this.isCurrent(lease)) return;
    editor.busy = true;
    editor.notice = undefined;
    editor.problem = undefined;
    this.requestUpdate();
    return lease;
  }

  private finish(editor: Editor, lease: SectionSession, outcome: string | undefined) {
    if (lease !== this.lease || !this.isCurrent(lease)) return false;
    editor.busy = false;
    if (outcome === "unconfirmed") editor.notice = unconfirmed;
    if (outcome === undefined) editor.notice = unchanged;
    if (outcome === "sign-in" && this.settings) signIn(this.ownerDocument, this.settings);
    this.requestUpdate();
    return true;
  }

  private addProxy = (network: string, name: string) => {
    if (this.proxy.busy) return;
    if (network && name) void this.writeProxy({ kind: "add", network, name });
    else {
      this.proxy.problem = network
        ? { code: "no_name", message: "Say what is at this address." }
        : { code: "no_address", message: "Give the address." };
      this.requestUpdate();
    }
  };

  private saveSecret = (secret: string, clientId: string) => {
    if (this.token.busy) return;
    if (secret) void this.writeToken({ kind: "save", secret, clientId });
    else {
      this.token.problem = {
        code: "no_credential",
        message: "Paste an API access token, or an OAuth client's secret.",
      };
      this.requestUpdate();
    }
  };

  private showEditor(editor: Editor, open: boolean) {
    editor.mode = open ? "editing" : "closed";
    editor.problem = undefined;
    this.requestUpdate();
  }

  private proxiesView() {
    const value = this.proxies.value;
    if (this.omitted(value)) return nothing;
    return proxiesPanel({
      value,
      editor: this.proxy,
      asking: this.asking,
      copyNotice: this.copyNotice,
      copy: (address) => void this.copy(address),
      question: (event, asking) => this.question(event, asking),
      edit: (open) => this.showEditor(this.proxy, open),
      add: this.addProxy,
      dialog: (asking, seen) =>
        questionView(asking, {
          confirm: this.confirm,
          seen,
          product: this.product,
          busy: this.proxy.busy,
          notice: this.proxy.notice,
          visible: this.settings?.visible ?? false,
          close: this.closeQuestion,
          write: (input) => void this.writeProxy(input),
        }),
    });
  }

  private tokenView() {
    if (this.omitted(this.tailscale.value)) return nothing;
    return tailscalePanel({
      value: this.tailscale.value,
      guide: this.guide("help.tailscale", "Tailscale guide"),
      product: this.product,
      editor: this.token,
      divider: !this.omitted(this.proxies.value),
      edit: (open) => this.showEditor(this.token, open),
      save: this.saveSecret,
      forget: () => void this.writeToken({ kind: "forget" }),
    });
  }

  protected override render() {
    if (!this.available) return nothing;
    return html`<section class="settings-page-card" id="network" tabindex="-1" aria-label="Network">
      <header class="section-head settings-page-card-head"><div class="settings-page-heading-row">
        <h2 class="settings-page-card-title">Network</h2><span class="settings-page-scope">Workshop</span>
      </div>${learnMore(settingsHelp.network)}</header>
      ${this.proxiesView()}${this.tokenView()}
    </section>`;
  }
}

customElements.define("settings-network", SettingsNetwork);
