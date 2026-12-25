import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { DiscoverPanel } from "../../settings/discover/panel";
import { RevisionPolicies } from "../../settings/revisions/panel";
import { StoragePanel } from "../../settings/storage/panel";
import { cardHelp, scopeBadge, settingsId } from "../../settings/ui";
import "./settings.css";
import "./discover.css";
import "../../settings/revisions/revisions.css";
import "../../settings/storage/storage.css";

class ProjectsSettings extends LitElement {
  static override properties = {
    settings: { attribute: false },
    runtime: { attribute: false },
  };

  declare settings: SectionContext | undefined;
  declare runtime: BrowserRuntime | undefined;
  private readonly discover = new DiscoverPanel(this, () => this.signIn());
  private readonly storage = new StoragePanel(this);
  private readonly revisions = new RevisionPolicies(this);
  private readonly libraryTitle = settingsId("library-title");
  private readonly shortcutTitle = settingsId("shortcut-title");
  private readonly hashChanged = () => this.discover.follow(this.ownerDocument.location?.hash ?? "");
  private activeRuntime: BrowserRuntime | undefined;
  private session: BrowserRuntime["session"] | undefined;
  private reportedSettings: SectionContext["reportAvailable"] | undefined;
  private reportedAvailable: boolean | undefined;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.ownerDocument.defaultView?.addEventListener("hashchange", this.hashChanged);
  }

  override disconnectedCallback() {
    this.ownerDocument.defaultView?.removeEventListener("hashchange", this.hashChanged);
    super.disconnectedCallback();
  }

  protected override willUpdate() {
    const { settings } = this;
    const runtime = settings && applies(settings) ? (this.runtime ?? runtimeFor(this.ownerDocument)) : undefined;
    const session = runtime?.session;
    if (this.activeRuntime !== runtime || this.session !== session) {
      this.activeRuntime = runtime;
      this.session = session;
      this.discover.use(runtime, settings?.returnUrl.hash ?? "");
    }
    const visible = Boolean(settings?.visible);
    this.revisions.use(visible ? runtime : undefined);
    this.storage.use(session?.access.role === "admin" ? runtime : undefined, visible);
    this.discover.prepare(visible);
  }

  protected override updated() {
    const { settings } = this;
    const visible = Boolean(settings?.visible);
    this.discover.sync(visible);
    if (!settings) return;
    // The parent combines this presentation signal with General's community
    // capability. It must not affect release membership or the Library route.
    const unavailable =
      this.discover.unavailable && (this.session?.access.role !== "admin" || this.storage.unavailable);
    const available = applies(settings) && !unavailable;
    if (this.reportedSettings !== settings.reportAvailable || this.reportedAvailable !== available) {
      this.reportedAvailable = available;
      this.reportedSettings = settings.reportAvailable;
      settings.reportAvailable(available);
    }
  }

  protected override render() {
    const { settings } = this;
    if (!settings || !applies(settings)) return nothing;
    if (!this.session || this.session.access.role === "guest") {
      return settings.visible ? html`<p role="status">Sign in to use Library settings.</p>` : nothing;
    }
    const admin = this.session.access.role === "admin";
    return html`<section class="projects-settings-content" aria-labelledby=${this.libraryTitle}
      ?hidden=${!settings.visible}>
      <h2 id=${this.libraryTitle} class="settings-page-sr-only projects-settings-title">Library</h2>
      ${this.discover.status()}
      <div class="settings-page-columns projects-settings-cards">
        ${admin ? this.storage.render() : nothing}
        ${this.discover.render()}
        ${this.shortcut(settings)}
        ${this.projectConfiguration(admin)}
      </div>
    </section>`;
  }

  private projectConfiguration(admin: boolean) {
    return html`<section class="settings-page-card projects-configuration-card" id="project-configuration" tabindex="-1" aria-label="Project configuration">
      <header class="section-head">
        <div class="settings-page-heading-row"><h2>Project configuration</h2>${admin ? scopeBadge("Workshop") : nothing}</div>
        ${admin ? nothing : html`<p>Changes apply to the selected project, not just your profile.</p>`}
        ${cardHelp("project-configuration")}
      </header>
      ${this.revisions.render(admin ? this.storage.locations : [])}
    </section>`;
  }

  private shortcut(settings: SectionContext) {
    const href = `${settings.ingressPath}/settings?category=general#connected-accounts`;
    const open = (event: MouseEvent) => {
      if (event.defaultPrevented || event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey)
        return;
      event.preventDefault();
      settings.navigate(href);
    };
    return html`<section class="settings-page-card projects-settings-accounts-shortcut" aria-labelledby=${this.shortcutTitle}
      id="library-accounts" tabindex="-1">
      <header class="section-head">
        <div class="settings-page-heading-row">
          <h2 id=${this.shortcutTitle}>Connected accounts</h2>${scopeBadge("Your profile")}
        </div>
        <p>Manage your printer and model site accounts in General.</p>
        ${cardHelp("library-accounts")}
      </header>
      <a class="projects-settings-shortcut-link" href=${href} @click=${open}>Manage connected accounts</a>
    </section>`;
  }

  private signIn() {
    const { settings } = this;
    if (!settings || settings.ingressPath) return;
    const hash = settings.returnUrl.hash;
    const next = `/settings?category=projects${hash === "#searxng-engines" || hash === "#discover-default-provider" ? hash : ""}`;
    this.ownerDocument.location?.assign(`/login?next=${encodeURIComponent(next)}`);
  }
}

function applies(settings: SectionContext) {
  return settings.installed.some(({ id }) => id === "projects");
}

export { ProjectsSettings as element };
