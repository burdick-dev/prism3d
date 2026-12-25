import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import { banner, button, cardHelp, scopeBadge, settingsId } from "../ui";
import { DiscoverError, type DiscoverSettings, discoverSettings, type SearchProvider } from "./api";
import { Communities } from "./communities";
import { DefaultProvider } from "./default-provider";
import { DiscoverEditor } from "./editor";
import { discoverGuide } from "./engine-views";
import { BuiltInSearch } from "./engines";
import { HostedProviders } from "./hosted";

export class DiscoverPanel {
  private readonly settings: ResourceController<DiscoverSettings>;
  private readonly editor: DiscoverEditor;
  private readonly communities: Communities;
  private readonly builtIn: BuiltInSearch;
  private readonly defaults: DefaultProvider;
  private readonly hosted: HostedProviders;
  private readonly providersTitle = settingsId("search-providers");
  private runtime: BrowserRuntime | undefined;
  private visited = false;

  constructor(host: LitElement, signIn: () => void) {
    this.settings = new ResourceController(host);
    this.editor = new DiscoverEditor(() => host.requestUpdate(), signIn);
    this.communities = new Communities(this.editor, () => host.requestUpdate());
    this.hosted = new HostedProviders(host, this.editor);
    this.builtIn = new BuiltInSearch(host, this.editor);
    this.defaults = new DefaultProvider(host, this.editor, (id) => this.manage(id));
  }

  use(runtime: BrowserRuntime | undefined, hash: string) {
    this.runtime = runtime;
    this.visited = false;
    this.builtIn.use(undefined);
    this.builtIn.reset();
    this.editor.reset(runtime);
    this.communities.reset();
    this.defaults.reset();
    this.hosted.reset();
    this.settings.use(runtime, runtime ? discoverSettings : undefined);
    this.follow(hash);
  }

  prepare(visible: boolean) {
    this.visited ||= visible;
    this.builtIn.use(this.visited && this.installed ? this.runtime : undefined);
  }

  follow(hash: string) {
    this.defaults.follow(hash);
    this.builtIn.follow(hash);
  }

  sync(visible: boolean) {
    this.defaults.sync(visible);
    this.builtIn.sync(visible);
    this.hosted.sync(visible);
  }

  private get data() {
    const value = this.settings.value;
    return value?.status === "ready" || value?.status === "failed" ? value.data : undefined;
  }

  private get installed() {
    return this.data?.providers.some(({ id }) => id === "searxng") ?? false;
  }

  get unavailable() {
    const value = this.settings.value;
    return (
      value?.status === "failed" &&
      !value.data &&
      value.error instanceof DiscoverError &&
      [401, 403, 404, 502, 503].includes(value.error.status)
    );
  }

  render() {
    const value = this.settings.value;
    switch (value?.status) {
      case "failed":
        return this.cards(value.data, true);
      case "ready":
        return this.cards(value.data, this.editor.feedback?.kind === "reload-error");
      case "signed-out":
      case "not-installed":
        return nothing;
      default:
        return html`<p class="settings-page-card" role="status">Loading Discover settings…</p>`;
    }
  }

  private cards(settings: DiscoverSettings | undefined, stale: boolean) {
    if (!settings) return this.retryCard(false);
    return html`${stale ? this.retryCard(true) : nothing}
      ${this.providers(settings, stale)}${this.communities.render(settings, stale)}`;
  }

  status() {
    const { action, feedback, busy } = this.editor;
    if (action !== "set_default_provider" && busy) {
      return html`<p class="projects-settings-edit-status" role="status">Updating Discover settings…</p>`;
    }
    if (action === "set_default_provider" || !feedback) return nothing;
    if (feedback.kind === "error") return banner(feedback.code, feedback.message);
    return feedback.kind === "success"
      ? html`<p class="projects-settings-edit-status" role="status" data-state=${feedback.code}>${feedback.message}</p>`
      : nothing;
  }

  private retryCard(hasAnswer: boolean) {
    const feedback = this.editor.feedback;
    const notice =
      feedback?.kind === "reload-error"
        ? banner(feedback.code, feedback.message)
        : banner(
            "discover_unavailable",
            hasAnswer
              ? "Could not refresh Discover settings. The last saved settings may be out of date."
              : "Discover settings are unavailable.",
          );
    return html`<section class="settings-page-card projects-settings-list">
      ${notice}
      <div>${button(
        "Retry Discover settings",
        () => {
          this.editor.clear();
          this.settings.retry();
        },
        { variant: "secondary", disabled: this.editor.busy },
      )}</div>
    </section>`;
  }

  private providers(settings: DiscoverSettings, stale: boolean) {
    if (this.installed && this.builtIn.hasPanel) return this.builtIn.renderPanel(stale);
    const hosted = settings.providers.filter(({ id }) => id !== "searxng");
    const vault = settings.credentials_available;
    const builtIn = this.installed && this.builtIn.data !== null;
    const rows = html`${this.builtIn.renderRow(builtIn)}${this.hostedRows(hosted, vault, builtIn, stale)}`;
    return html`<section class="settings-page-card projects-settings-list" aria-labelledby=${this.providersTitle} id="search-providers" tabindex="-1">
      <div class="settings-page-heading-row"><h3 class="projects-settings-card-title" id=${this.providersTitle}>Search providers</h3>
        ${scopeBadge("Your profile")}</div>
      <p class="quiet">${
        builtIn
          ? "Discover searches with one provider at a time. Only you can use your hosted connections."
          : "Without built-in search, Discover needs at least one hosted provider."
      }</p>
      ${cardHelp("search-providers")}
      ${this.defaults.render(settings, builtIn ? this.builtIn.installedCatalog : null, rows, stale)}
      ${this.hosted.renderDialog(hosted, vault, stale)}
    </section>`;
  }

  private hostedRows(hosted: SearchProvider[], vault: boolean, builtIn: boolean, stale: boolean) {
    if (!hosted.length) return builtIn ? nothing : html`<p>No web search providers are available.</p>`;
    return html`${vault ? nothing : hostedSetup()}
      ${hosted.map((provider) => this.hosted.row({ provider, vault }, stale))}`;
  }

  private manage(id: string) {
    if (id === "searxng") {
      this.builtIn.open();
      return;
    }
    const { data } = this;
    const provider = data?.providers.find((provider) => provider.id === id);
    if (provider && (data?.credentials_available || provider.has_api_key || provider.key_needs_replacement)) {
      this.hosted.open(provider);
    }
  }
}

function hostedSetup() {
  return html`<p class="quiet">To use hosted search, ask the workshop operator to set <code>PROJECT_DISCOVER_KEY</code>.
    <a class="projects-settings-link" href=${discoverGuide} target="_blank" rel="noreferrer">Set up Discover →</a></p>`;
}
