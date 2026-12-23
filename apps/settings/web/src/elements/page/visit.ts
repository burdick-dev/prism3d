import { html, LitElement, nothing } from "lit";
import type {
  SectionContext,
  SettingsContext,
  SettingsSession,
  SignInPolicy,
} from "../../../../../../shared/web/src/settings";
import { hasAccounts, SettingsAccounts } from "./accounts";
import {
  categories,
  cleanReturn,
  followSettingsLink,
  localSettingsAddress,
  normalizeSettingsAddress,
  type OwnerCategory,
  readSettingsAddress,
} from "./address";
import { observeColumns } from "./columns";
import { revealBookmark } from "./focus";
import { contributes, general, placement } from "./general";
import { settingsHeader } from "./header";

export type VisitContext = SettingsContext & { readonly session: SettingsSession };

/** Each verified session gets its own visit, history observer, and editor lifetimes. */
export class SettingsVisit extends LitElement {
  static override properties = { context: { attribute: false } };
  declare context: VisitContext;
  private address = readSettingsAddress(new URL(window.location.href));
  private returnUrl = new URL(window.location.href);
  private policy: SignInPolicy = "loading";
  private available = new Map<string, boolean>();
  private accounts: SettingsAccounts | undefined;
  private accountReturn = this.returnUrl;
  private accountsShown = false;
  private pageHidden = false;
  private listeners: AbortController | undefined;
  private stopColumns: (() => void) | undefined;
  private stopReveal: (() => void) | undefined;
  private restoreLink = false;
  private openedSettings = false;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.listeners = new AbortController();
    const { signal } = this.listeners;
    const view = this.ownerDocument.defaultView;
    view?.addEventListener("popstate", this.onHistory, { signal });
    view?.addEventListener("hashchange", this.onHistory, { signal });
    view?.addEventListener("focus", this.clearAccounts, { signal });
    view?.addEventListener("pagehide", this.onPageHide, { signal });
    view?.addEventListener("pageshow", this.onPageShow, { signal });
    this.ownerDocument.addEventListener("visibilitychange", this.clearAccounts, { signal });
    this.stopColumns = observeColumns(this);
    if (view) normalizeSettingsAddress(view);
  }

  override disconnectedCallback() {
    this.listeners?.abort();
    this.stopColumns?.();
    this.stopReveal?.();
    super.disconnectedCallback();
  }

  protected override firstUpdated() {
    this.focusAddress();
  }

  protected override render() {
    const enabled = categories.filter((category) => category.id === "general" || this.offered(category));
    const requested = enabled.find(({ id }) => id === this.address.category);
    const active = requested?.id ?? "general";
    const overlay = active === "printers" && this.overlaysAllowed && this.address.overlays;
    if (!overlay) this.openedSettings = true;
    const generalVisible = active === "general" && !overlay;
    const context = this.sectionContext(generalVisible, "general");
    return html`
      <div class="settings-page-surface" @click=${(event: MouseEvent) => followSettingsLink(event, this.navigate)}>
        ${
          this.openedSettings
            ? html`<div ?hidden=${overlay}>
          ${settingsHeader(this.context.ingressPath, active, new Set(enabled.map(({ id }) => id)))}
          ${requested ? nothing : this.unavailable()}
          <div ?hidden=${!generalVisible}>${general(context, this.personalAccounts(context))}</div>
          ${categories.map((item) => (item.id === "general" ? nothing : this.ownerPane(item, active === item.id && !overlay)))}
        </div>`
            : nothing
        }
        ${
          this.overlaysAllowed
            ? html`
          <div ?hidden=${!overlay}>
            ${placement(this.sectionContext(overlay, "overlays"), "printers", "printers-streaming-overlays")}
          </div>`
            : nothing
        }
      </div>
    `;
  }

  protected override updated() {
    if (!this.restoreLink) return;
    this.restoreLink = false;
    // Owner elements must release any native dialog in the old pane before
    // the document can move focus back into category navigation.
    this.ownerDocument.defaultView?.requestAnimationFrame(() => this.focusCategory());
  }

  private ownerPane(category: OwnerCategory, visible: boolean) {
    if (!this.admitted(category)) return nothing;
    return html`<div ?hidden=${!visible}>${placement(
      this.sectionContext(visible, category.id),
      category.id,
      category.section,
    )}</div>`;
  }

  private personalAccounts(context: SectionContext) {
    if (this.pageHidden || this.ownerDocument.hidden || !hasAccounts(context)) return undefined;
    this.accounts ??= new SettingsAccounts();
    this.accounts.settings = {
      ...context,
      returnUrl: this.accountReturn,
      reportAvailable: this.reportCommunityAvailable,
    };
    // A community account can be the Library category's only available
    // section. Check its status even on a direct Library bookmark.
    this.accounts.preloadCommunity = this.address.category === "projects";
    if (context.visible) this.accountsShown = true;
    return this.accounts;
  }

  private get overlaysAllowed() {
    return (
      this.context.session.access.role === "admin" &&
      contributes(this.context, "printers", "printers-streaming-overlays")
    );
  }

  private admitted({ id, section }: OwnerCategory) {
    return (
      contributes(this.context, id, section) &&
      (id !== "filament" || this.context.invoiceAi || this.context.session.access.role === "admin")
    );
  }

  private offered(category: OwnerCategory) {
    if (!this.admitted(category)) return false;
    if (this.available.get(category.id) !== false) return true;
    if (category.id === "printers") return this.overlaysAllowed;
    return category.id === "projects" && this.communityAvailable();
  }

  private communityAvailable() {
    return (
      contributes(this.context, "projects", "projects-connected-account") && this.available.get("community") !== false
    );
  }

  private unavailable() {
    const unavailable = categories.find((item) => item.id === this.address.category);
    return unavailable && unavailable.id !== "general" && this.admitted(unavailable)
      ? html`<p class="settings-page-unavailable" role="status">${unavailable.label} settings are not available here.</p>`
      : nothing;
  }

  private sectionContext(visible: boolean, section: string): SectionContext {
    return {
      ...this.context,
      visible,
      policy: this.context.ingressPath ? "required" : this.policy,
      returnUrl: this.returnUrl,
      reportAvailable: (available) => this.reportAvailable(section, available),
      reportPolicy: this.reportPolicy,
      navigate: this.navigate,
    };
  }

  private reportAvailable(section: string, available: boolean) {
    if (!this.isConnected || this.available.get(section) === available) return;
    const focused = this.ownerDocument.activeElement;
    this.available.set(section, available);
    if (!available && focused instanceof HTMLAnchorElement && focused.matches(".settings-page-category")) {
      const id = readSettingsAddress(new URL(focused.href)).category;
      const category = categories.find((item) => item.id === id);
      if (category && category.id !== "general" && !this.offered(category)) this.restoreLink = true;
    }
    this.requestUpdate();
  }

  private reportCommunityAvailable = (available: boolean) => this.reportAvailable("community", available);

  private reportPolicy = (policy: SignInPolicy) => {
    if (!this.isConnected || this.policy === policy) return;
    this.policy = policy;
    this.requestUpdate();
  };

  private clearAccounts = () => {
    this.accounts = undefined;
    if (this.accountsShown) this.accountReturn = cleanReturn(this.returnUrl);
    this.requestUpdate();
  };

  private onPageHide = () => {
    this.pageHidden = true;
    this.clearAccounts();
  };

  private onPageShow = (event: PageTransitionEvent) => {
    this.pageHidden = false;
    if (event.persisted) this.clearAccounts();
  };

  private onHistory = () => {
    const view = this.ownerDocument.defaultView;
    if (!view) return;
    const next = readSettingsAddress(new URL(view.location.href));
    this.restoreLink =
      !next.target && (next.category !== this.address.category || next.overlays !== this.address.overlays);
    this.address = next;
    normalizeSettingsAddress(view);
    this.focusAddress();
    this.requestUpdate();
  };

  private focusAddress() {
    this.stopReveal?.();
    if (this.address.target) this.stopReveal = revealBookmark(this, this.address.target);
  }

  private focusCategory() {
    if (this.isConnected && !this.address.target)
      this.querySelector<HTMLElement>(".settings-page-category[aria-current]")?.focus();
  }

  private navigate = (href: string) => {
    const view = this.ownerDocument.defaultView;
    if (!view) return false;
    const url = localSettingsAddress(view, this.context.ingressPath, href);
    if (!url) return false;
    if (url.href !== view.location.href) {
      view.history.pushState(null, "", url);
      this.onHistory();
      this.restoreLink = false;
    }
    return true;
  };
}

customElements.define("settings-visit", SettingsVisit);
