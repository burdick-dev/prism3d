import { html, LitElement, nothing } from "lit";
import type {
  SectionContext,
  SettingsContext,
  SettingsSession,
  SignInPolicy,
} from "../../../../../../shared/web/src/settings";
import { settingsRuntime } from "../../settings-runtime";
import {
  type Category,
  categoryOfFocus,
  cleanReturn,
  focusActiveCategory,
  followSettingsLink,
  localSettingsAddress,
  normalizeSettingsAddress,
  type OwnerCategory,
  ownerCategories,
  readSettingsAddress,
  revealBookmark,
} from "./address";
import { observeColumns } from "./columns";
import { categoryUnavailable, general, settingsHeader } from "./general";
import { VisitHelp } from "./help";
import { contributes, hasAccounts, placement, SettingsAccounts } from "./placement";
import "../../sections/storage/section";

export type VisitContext = SettingsContext & { readonly session: SettingsSession };

/** Each verified session gets its own visit, history observer, and editor lifetimes. */
export class SettingsVisit extends LitElement {
  static override properties = { context: { attribute: false } };
  declare context: VisitContext;
  declare private address: ReturnType<typeof readSettingsAddress>;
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
  readonly #help = new VisitHelp(this);

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.address = readSettingsAddress(new URL(window.location.href), settingsRuntime(this).installed);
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
    const enabled = new Set<Category>([
      "general",
      "storage",
      ...ownerCategories.filter((item) => this.offered(item)).map(({ id }) => id),
    ]);
    const active = enabled.has(this.address.category) ? this.address.category : "general";
    const overlay = active === "printers" && this.overlaysAllowed && this.address.overlays;
    this.openedSettings ||= !overlay;
    return html`<div class="settings-page-visit"><div class="settings-page-surface" @click=${(event: MouseEvent) => followSettingsLink(event, this.navigate)}>
      ${this.openedSettings ? this.categoryPanes(enabled, active, overlay) : nothing}
      ${this.overlaysAllowed ? this.overlayPane(overlay) : nothing}
    </div>${this.#help.render()}</div>`;
  }

  private categoryPanes(enabled: ReadonlySet<Category>, active: Category, overlay: boolean) {
    const context = this.sectionContext(active === "general" && !overlay, "general");
    return html`<div ?hidden=${overlay}>
      ${settingsHeader(this.context.ingressPath, active, enabled)}
      ${categoryUnavailable(this.unavailableLabel(active))}
      <div ?hidden=${!context.visible}>${general(context, this.personalAccounts(context))}</div>
      ${ownerCategories.map((item) => this.ownerPane(item, active === item.id && !overlay))}
      <settings-storage ?hidden=${active !== "storage"}
        .settings=${this.sectionContext(active === "storage" && !overlay, "storage")}></settings-storage>
    </div>`;
  }

  private overlayPane(show: boolean) {
    return html`<div ?hidden=${!show}>
      ${placement(this.sectionContext(show, "overlays"), "printers", "printers-streaming-overlays")}
    </div>`;
  }

  protected override updated() {
    if (!this.restoreLink) return;
    this.restoreLink = false;
    // Owner elements must release any native dialog in the old pane before
    // the document can move focus back into category navigation.
    this.ownerDocument.defaultView?.requestAnimationFrame(() => {
      if (!this.address.target) focusActiveCategory(this);
    });
  }

  private ownerPane(category: OwnerCategory, visible: boolean) {
    if (!this.admitted(category)) return nothing;
    const context = this.sectionContext(visible, category.id);
    return html`<div ?hidden=${!visible}>${placement(context, category.id, category.section)}</div>`;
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
    const admin = this.context.session.access.role === "admin";
    return admin && contributes(this.context, "printers", "printers-streaming-overlays");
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

  private unavailableLabel(active: Category) {
    if (active === this.address.category) return undefined;
    return ownerCategories.find((item) => item.id === this.address.category && this.admitted(item))?.label;
  }

  private sectionContext(visible: boolean, section: string): SectionContext {
    return {
      ...this.context,
      visible,
      policy: this.context.ingressPath ? "required" : this.policy,
      returnUrl: section === "overlays" ? new URL(window.location.href) : this.returnUrl,
      reportAvailable: (available) => this.reportAvailable(section, available),
      reportPolicy: this.reportPolicy,
      navigate: this.navigate,
    };
  }

  private reportAvailable(section: string, available: boolean) {
    if (!this.isConnected || this.available.get(section) === available) return;
    this.available.set(section, available);
    const focusedId = categoryOfFocus(this);
    const focused = ownerCategories.find(({ id }) => id === focusedId);
    if (!available && focused && !this.offered(focused)) this.restoreLink = true;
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
    const next = readSettingsAddress(new URL(view.location.href), settingsRuntime(this).installed);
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
