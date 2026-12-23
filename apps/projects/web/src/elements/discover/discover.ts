import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { isEngineIssue } from "../../discover/data";
import { engineIssue, hasBuiltIn, providerChoices } from "../../discover/providers";
import { SubmittedSearch } from "../../discover/search";
import { DiscoverHandoff } from "../../intake/discover-handoff";
import { signInHref } from "../../screen/navigation";
import { projectsHref, projectsIngress } from "../../screen/owner";
import { banner, importLink, librarySections } from "../../screen/ui";
import type { DiscoverSettings } from "../../settings/discover/api";
import { DiscoverConnections } from "./connections";
import { chip, searchForm } from "./controls";
import { ModelDetails } from "./details";
import { engineSetup, providerSetup, type Recovery, settingsNotice, setup, signInNotice } from "./feedback";
import type { ImportAction } from "./gallery";
import { Masonry } from "./masonry";
import { submittedResults } from "./results";
import "./discover.css";
import "./details.css";
import "../../intake/discover-handoff.css";

let nextDiscover = 0;
const librarySettings = "/settings?category=projects";

class ProjectsDiscover extends LitElement {
  static override properties = {
    runtime: { attribute: false },
  };

  declare runtime: BrowserRuntime | undefined;
  private activeRuntime: BrowserRuntime | undefined;
  private session: BrowserRuntime["session"] | undefined;
  private readonly connections = new DiscoverConnections(this);
  private readonly search = new SubmittedSearch(this, () => this.connections.engines.retry());
  private readonly titlePrefix = `projects-discover-${++nextDiscover}`;
  private readonly details = new ModelDetails(this, `${this.titlePrefix}-details`);
  private readonly handoff = new DiscoverHandoff(this);
  private input = "";
  private selected: string | undefined;
  private readonly excluded = new Set<string>();
  private readonly failedThumbnails = new Set<string>();
  private signInRequested = false;

  constructor() {
    super();
    new Masonry(this);
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate() {
    const runtime = this.runtime ?? runtimeFor(this.ownerDocument);
    if (this.activeRuntime !== runtime || this.session !== runtime.session) {
      this.reset();
      this.activeRuntime = runtime;
      this.session = runtime.session;
    }
    this.connections.use(runtime);
    this.search.use(runtime);
    this.handoff.use(this.signedOut ? undefined : runtime, this.connections.intakeLibrary);
  }

  protected override updated() {
    this.details.sync(!this.signedOut);
    if (this.signedOut && this.session && this.session.access.role !== "guest") this.requireSignIn();
  }

  override disconnectedCallback() {
    this.reset();
    super.disconnectedCallback();
  }

  private reset() {
    this.input = "";
    this.selected = undefined;
    this.excluded.clear();
    this.failedThumbnails.clear();
    this.search.reset();
    this.details.reset();
    this.signInRequested = false;
  }

  private get signedOut() {
    return this.connections.signedOut || this.search.state?.status === "signed_out";
  }

  protected override render() {
    const canImport = !this.signedOut && this.connections.canImport;
    const results = this.search.state?.matches?.results ?? [];
    const importAction: ImportAction = (result) => (canImport ? this.handoff.action(result) : nothing);
    return html`
      <header class="projects-discover-view-header">
        <h1 class="projects-discover-view-title">Library</h1>
        ${canImport ? importLink({ results }, "projects-discover-view-primary") : nothing}
      </header>
      ${librarySections(true, "projects-discover-view-chip")}
      ${this.body(importAction)}
      ${this.signedOut ? nothing : this.details.render(importAction)}
      ${this.signedOut ? nothing : this.handoff.render()}
    `;
  }

  private body(importAction: ImportAction) {
    if (this.signedOut) return signInNotice(this.ownerDocument);
    const { connections } = this;
    const { configuration: settings } = connections;
    const state = connections.settings.value?.status;
    const failed = state === "failed" || state === "not-installed";
    const notice = failed
      ? settingsNotice(Boolean(settings), state === "failed", () => connections.settings.retry())
      : nothing;
    if (!settings) return failed ? notice : html`<p role="status">Loading Discover…</p>`;
    return html`${notice}${this.configured(settings, importAction)}`;
  }

  private configured(settings: DiscoverSettings, importAction: ImportAction) {
    const { catalog, checkingEngines } = this.connections;
    if (checkingEngines && this.needsInitialEngineChoice(settings))
      return html`<p role="status">Loading search providers…</p>`;
    const providers = providerChoices(settings, catalog, checkingEngines, this.search.blocked, this.selected);
    const settingsHref = projectsHref(this.ownerDocument, librarySettings);
    if (!providers.active) return setup(settings, settingsHref);
    const recovery = {
      settings: settingsHref,
      switchProvider: providers.canSwitch ? () => this.focusControl("select") : undefined,
    };
    const flags = this.renderFlags(providers.active, catalog);
    return html`
      ${this.form(settings, providers)}
      ${this.catalogNotice(this.connections.catalogUnavailable(providers.active.id))}
      ${this.providerNotice(providers.active, flags, recovery)}
      ${this.results(settings, providers, flags.needsSetup, recovery, importAction)}
    `;
  }

  private needsInitialEngineChoice({ default_provider }: DiscoverSettings) {
    if (this.selected) return false;
    return !default_provider || default_provider === "searxng";
  }

  private form(settings: DiscoverSettings, providers: ReturnType<typeof providerChoices>) {
    const { active } = providers;
    const { communities } = settings;
    const domains = communities.map(({ domain }) => domain).filter((domain) => !this.excluded.has(domain));
    const query = this.input.trim();
    const waiting = this.search.state?.status === "pending" && !this.search.state.matches;
    return searchForm({
      input: this.input,
      providers,
      catalog: this.connections.catalog,
      communities,
      domains,
      ready: Boolean(active?.usable && query && domains.length && !waiting),
      onInput: (value) => {
        this.input = value;
        this.requestUpdate();
      },
      onProvider: (id) => {
        this.selected = id;
        this.requestUpdate();
      },
      onToggle: (domain, selected) => {
        if (selected) this.excluded.delete(domain);
        else this.excluded.add(domain);
        this.requestUpdate();
      },
      submit: () => {
        if (active?.usable) this.search.submit({ provider: active.id, query, domains });
      },
    });
  }

  private renderFlags(
    active: NonNullable<ReturnType<typeof providerChoices>["active"]>,
    catalog: DiscoverConnections["catalog"],
  ) {
    const builtin = active.id === "searxng" && hasBuiltIn(this.connections.configuration);
    const engineSetup = builtin ? engineIssue(catalog) : undefined;
    return { engineSetup, needsSetup: builtin ? active.isDefault && Boolean(engineSetup) : !active.usable };
  }

  private providerNotice(
    { name, isDefault }: NonNullable<ReturnType<typeof providerChoices>["active"]>,
    { engineSetup: issue, needsSetup }: ReturnType<ProjectsDiscover["renderFlags"]>,
    recovery: Recovery,
  ) {
    if (needsSetup) return providerSetup(name, isDefault, recovery);
    return issue && !isEngineIssue(this.search.state?.status) ? engineSetup(issue, recovery) : nothing;
  }

  private catalogNotice(unavailable: boolean) {
    return unavailable
      ? html`<section class="projects-discover-view-panel">
          ${banner("The built-in engine list is unavailable. Your saved choices haven’t changed.", "engine_list_unavailable")}
          ${chip("Reload engine list", () => this.connections.engines.retry())}
        </section>`
      : nothing;
  }

  private results(
    settings: DiscoverSettings,
    { active, choices }: ReturnType<typeof providerChoices>,
    needsSetup: boolean,
    recovery: Recovery,
    importAction: ImportAction,
  ) {
    const submitted = this.search.state?.request.scope;
    if (!submitted) return nothing;
    const provider = choices.find(({ id }) => id === submitted.provider)?.name ?? submitted.provider;
    return submittedResults({
      search: this.search,
      provider,
      staged: active?.id !== submitted.provider ? active?.name : undefined,
      isDefault: submitted.provider === settings.default_provider,
      setupAlreadyShown: needsSetup && active?.id === submitted.provider,
      communities: settings.communities,
      titlePrefix: this.titlePrefix,
      details: this.details,
      importAction,
      failedThumbnails: this.failedThumbnails,
      thumbnailFailed: (src) => {
        this.failedThumbnails.add(src);
        this.requestUpdate();
      },
      recovery,
      edit: () => this.focusControl("input[type=search]"),
      broaden: () => {
        const { provider, query } = submitted;
        this.input = query;
        this.excluded.clear();
        const domains = settings.communities.map(({ domain }) => domain);
        if (domains.length) this.search.submit({ provider, query, domains });
      },
    });
  }

  private focusControl(selector: string) {
    this.querySelector<HTMLElement>(`.projects-discover-view-search ${selector}`)?.focus();
  }

  private requireSignIn() {
    const page = this.ownerDocument;
    if (this.signInRequested || projectsIngress(page)) return;
    this.signInRequested = true;
    page.location.assign(signInHref(page));
  }
}

export { ProjectsDiscover as element };
