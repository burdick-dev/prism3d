import { html, type LitElement, nothing } from "lit";
import { banner, button, settingsId } from "../ui";
import type { DiscoverSettings, Engines } from "./api";
import { defaultOptions, type ProviderOption } from "./default-options";
import type { DiscoverEditor } from "./editor";

type Mode = "list" | "entry" | "linked" | "summary" | "picker";
type Model = ReturnType<typeof defaultOptions>;
type State = { model: Model; disabled: boolean; saving: boolean };
const noDefault: ProviderOption = {
  id: "",
  name: "No default",
  usable: true,
  detail: "Discover opens with the first provider you can use",
};

export class DefaultProvider {
  private mode: Mode = "list";
  private choice: string | null | undefined;
  private focusPending = false;
  private readonly id = settingsId("default-provider");

  constructor(
    private readonly host: LitElement,
    private readonly editor: DiscoverEditor,
    private readonly manage: (id: string) => void,
  ) {}

  reset() {
    this.mode = "list";
    this.choice = undefined;
    this.focusPending = false;
  }

  follow(hash: string) {
    if (this.mode === "list" && hash === "#discover-default-provider") this.go("linked");
  }

  sync(visible: boolean) {
    const selector = this.mode === "list" ? `#${this.id}-opener button` : `#${this.id}`;
    const target = this.host.querySelector<HTMLElement>(selector);
    if (!visible || !this.focusPending || !target) return;
    target.focus();
    this.focusPending = false;
  }

  render(settings: DiscoverSettings, catalog: Engines | null | undefined, providers: unknown, stale: boolean) {
    const model = defaultOptions(settings, catalog);
    const state = { model, disabled: stale || this.editor.busy, saving: this.ownsSave && this.editor.busy };
    return html`<div>
      ${
        this.mode === "list"
          ? this.row(state, catalog === undefined)
          : this.panel(state, settings, catalog === undefined)
      }
    </div>
    <div class="projects-settings-default-rows" ?hidden=${this.mode !== "list"}>${providers}</div>`;
  }

  private get ownsSave() {
    return this.editor.action === "set_default_provider";
  }

  private row({ model, disabled }: State, loading: boolean) {
    return html`<fieldset id=${`${this.id}-opener`} class="projects-settings-connection" aria-label="Default for Discover">
      <div><strong class="projects-settings-connection-name">Default for Discover</strong>
        <p class="projects-settings-connection-detail">${rowDetail(model.current, loading)}</p></div>
      ${button("Change", () => this.go("entry"), { variant: "secondary", disabled })}
    </fieldset>`;
  }

  private panel(state: State, settings: DiscoverSettings, loading: boolean) {
    const view = providerView(this.mode, state.model, loading);
    // Resolve the opening destination once; a cache update during a save
    // must not replace the active editor before that save is acknowledged.
    if (view !== "loading") this.mode = view;
    const feedback = this.ownsSave ? this.editor.feedback : undefined;
    return html`<section class="projects-settings-default-panel" aria-labelledby=${this.id}>
      <h4 class="projects-settings-card-title projects-settings-default-title" id=${this.id} tabindex="-1">
        ${view === "picker" ? "Choose a default search provider" : "Default search provider"}
      </h4>
      ${feedback?.kind === "error" ? banner(feedback.code, feedback.message) : nothing}
      ${this.panelBody(view, state, settings, feedback?.kind === "success")}
    </section>`;
  }

  private panelBody(view: ReturnType<typeof providerView>, state: State, settings: DiscoverSettings, saved: boolean) {
    if (view === "picker") return this.picker(state);
    if (view === "summary") return this.summary(state, settings, saved);
    return html`<p role="status">Loading search engines…</p>
      ${button("Back to Search providers", () => this.go("list"), { variant: "secondary" })}`;
  }

  private picker({ model, disabled, saving }: State) {
    const { current, options } = model;
    const draft = this.choice === undefined ? (current?.id ?? null) : this.choice;
    const canSave =
      !disabled &&
      draft !== (current?.id ?? null) &&
      (draft === null || options.some((option) => option.id === draft && option.usable));
    const submit = (event: Event) => {
      event.preventDefault();
      if (canSave) void this.save(draft);
    };
    return html`<form class="projects-settings-default-picker" aria-busy=${saving} @submit=${submit}>
      <p class="quiet">Discover opens with the provider you choose here. Only providers you can use right now can be
        chosen. Saving sends no search, and switching provider in Discover still lasts for that visit only.</p>
      <fieldset class="projects-settings-default-options" aria-labelledby=${this.id} ?disabled=${disabled}>
        ${this.radio(noDefault, draft === null)}
        ${options.map((option) => this.radio(option, draft === option.id, current?.id === option.id))}
      </fieldset>
      <p class="quiet">Providers that are not set up or cannot be used are shown but cannot be chosen.</p>
      <div class="projects-settings-actions">
        ${button(saving ? "Saving…" : "Save", undefined, { variant: "secondary", type: "submit", disabled: !canSave })}
        ${button("Cancel", () => this.go("list"), { variant: "secondary", disabled: this.editor.busy })}
      </div>
    </form>`;
  }

  private radio(option: ProviderOption, checked: boolean, current = false) {
    const index = option.id ? encodeURIComponent(option.id) : "none";
    const name = `${this.id}-label-${index}`;
    const detail = `${this.id}-detail-${index}`;
    return html`<label class="projects-settings-default-option" data-unavailable=${!option.usable}>
      <input class="projects-settings-default-radio" type="radio" name=${this.id} value=${option.id} .checked=${checked} ?disabled=${!option.usable}
        aria-labelledby=${name} aria-describedby=${detail} @change=${() => {
          this.choice = option.id || null;
          this.host.requestUpdate();
        }} />
      <span><span id=${name}>${option.name}</span>
        <span id=${detail}> · ${option.detail}${current ? " · Current" : ""}</span></span>
    </label>`;
  }

  private summary(state: State, settings: DiscoverSettings, saved: boolean) {
    const { current, first } = state.model;
    const { status, tone, detail } = summaryStatus(current, first);
    return html`<p class="quiet">Discover opens with this provider on each new visit. Switching provider in Discover
      lasts for that visit only. The choice is yours alone. Saving or clearing it sends no search.</p>
      <dl class="projects-settings-summary">
        <dt class="projects-settings-term">Status</dt><dd class="projects-settings-description">
          <span class="projects-settings-check status-mark ${tone}">${status}</span>
          ${saved && current ? html`<small class="quiet">Saved just now</small>` : nothing}</dd>
        <dt class="projects-settings-term">Default for Discover</dt><dd class="projects-settings-description">${current?.name ?? "None"}</dd>
      </dl>
      ${
        saved && current?.usable
          ? html`<p class="quiet" role="status" data-state="default-saved">Saved. Your next Discover visit opens with
          ${current.name}. Nothing was searched, and results already on screen stay as they are.</p>`
          : html`<p class=${tone === "failed" ? "projects-settings-default-unavailable" : "quiet"}>${detail}</p>`
      }
      ${this.summaryActions(settings, state)}`;
  }

  private summaryActions(settings: DiscoverSettings, { model: { current, first }, disabled, saving }: State) {
    const action = { variant: "secondary", disabled } as const;
    const canManage =
      current &&
      !current.usable &&
      (current.id === "searxng" || settings.providers.some(({ id }) => id === current.id));
    return html`<div class="projects-settings-actions">
      ${
        canManage
          ? button(
              `Manage ${current.name}`,
              () => {
                this.go("list");
                this.focusPending = false;
                this.manage(current.id);
              },
              action,
            )
          : nothing
      }
      ${current || first ? button(current ? "Change default" : "Choose default", () => this.go("picker"), action) : nothing}
      ${current ? button(saving ? "Saving…" : "Clear default", () => void this.save(null), action) : nothing}
      ${button("Back to Search providers", () => this.go("list"), { ...action, disabled: this.editor.busy })}
    </div>`;
  }

  private go(mode: Mode) {
    if (this.editor.busy) return;
    if (this.ownsSave) this.editor.clear();
    this.choice = undefined;
    this.mode = mode;
    this.focusPending = true;
    this.host.requestUpdate();
  }

  private async save(provider: string | null) {
    if (await this.editor.save({ action: "set_default_provider", default_provider: provider })) {
      this.mode = "summary";
      this.choice = undefined;
    }
    this.focusPending = true;
    this.host.requestUpdate();
  }
}

function providerView(mode: Mode, { current, first }: Model, loading: boolean) {
  if (mode !== "entry" && mode !== "linked") return mode;
  if (loading && (!current || current.id === "searxng")) return "loading";
  const pick = mode === "entry" ? current?.usable === true : !current && Boolean(first);
  return pick ? "picker" : "summary";
}

function rowDetail(current: ProviderOption | undefined, loading: boolean) {
  if (!current) return "None · Opens with the first provider you can use";
  if (current.id === "searxng" && loading) return `${current.name} · Loading search engines…`;
  if (current.usable) return `${current.name} · Discover opens with it`;
  return html`<span class="projects-settings-default-unavailable">${current.name} · Unavailable · Discover does not switch for you</span>`;
}

function summaryStatus(current?: ProviderOption, first?: ProviderOption) {
  if (current?.usable) return { status: "Ready", detail: `${current.name} is your default for Discover.`, tone: "" };
  if (current) {
    return {
      status: "Unavailable",
      tone: "failed",
      detail: `${current.name} is no longer available for Discover. Discover does not switch to another provider for you. Fix the connection, choose another default, or clear it.`,
    };
  }
  return {
    status: first ? "No default" : "No provider you can use",
    tone: "pending",
    detail: first
      ? `Discover opens with the first provider you can use, which is ${first.name} right now.`
      : "Set up built-in search engines or connect a hosted provider in Search providers, then choose a default.",
  };
}
