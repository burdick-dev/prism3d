import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import { banner, button, cardHelp, settingsId } from "../ui";
import { type Engines, engineCatalog, saveEngines, testEngines } from "./api";
import type { DiscoverEditor } from "./editor";
import {
  type CheckResult,
  checkStatus,
  engineLabel,
  engineOptions,
  notInstalled,
  overviewSelection,
  testNotice,
} from "./engine-views";

type Mode = "list" | "overview" | "picker";
type Check = { selection: string; result: CheckResult };

export class BuiltInSearch {
  private mode: Mode = "list";
  private edited: string[] | undefined;
  private saveState: "idle" | "busy" | "saved" | "failed" | "unread" = "idle";
  private checking = false;
  private checked: Check | undefined;
  private generation = 0;
  private runtime: BrowserRuntime | undefined;
  private readonly catalog: ResourceController<Engines | null>;
  private readonly id = settingsId("searxng");
  private focusPending = false;

  constructor(
    private readonly host: LitElement,
    private readonly editor: DiscoverEditor,
  ) {
    this.catalog = new ResourceController(host);
  }

  use(runtime: BrowserRuntime | undefined) {
    if (this.runtime === runtime) return;
    this.runtime = runtime;
    this.catalog.use(runtime, runtime ? engineCatalog : undefined);
  }

  reset() {
    this.generation++;
    this.mode = "list";
    this.edited = undefined;
    this.checked = undefined;
    this.checking = false;
    this.saveState = "idle";
    this.focusPending = false;
  }

  follow(hash: string) {
    if (this.mode === "list" && hash === "#searxng-engines") this.go("picker");
    if (this.mode === "list" && hash === "#built-in-search") this.open();
  }

  sync(visible: boolean) {
    const selector = this.mode === "list" ? `#${this.id}-row button` : `#${this.id}`;
    const target = this.host.querySelector<HTMLElement>(selector);
    if (!visible || !this.focusPending || !target) return;
    target.focus();
    this.focusPending = false;
  }

  get data() {
    const value = this.catalog.value;
    return value?.status === "ready" || value?.status === "failed" ? value.data : undefined;
  }

  get installedCatalog() {
    return this.catalog.value?.status === "failed" ? null : this.data;
  }

  open() {
    this.go("overview");
  }

  renderRow(installed: boolean) {
    if (!installed || this.data === null) return notInstalled();
    const selected = this.data?.selected;
    const fetching = this.catalog.value?.status === "loading";
    return html`<fieldset id=${`${this.id}-row`} class="projects-settings-connection" aria-label="SearXNG">
      <div><strong class="projects-settings-connection-name">SearXNG</strong>
        <p class="projects-settings-connection-detail">Built in · No key · ${engineLabel(selected, fetching)}</p></div>
      ${button("Manage", () => this.open(), { variant: "secondary" })}
    </fieldset>`;
  }

  renderPanel(staleSettings: boolean) {
    const title = this.mode === "overview" ? "Built-in search (SearXNG)" : "Choose search engines";
    return html`<section class="settings-page-card projects-settings-list" aria-labelledby=${this.id} id="built-in-search" tabindex="-1">
      <h3 class="projects-settings-card-title" id=${this.id} tabindex="-1">${title}</h3>
      ${cardHelp("built-in-search")}
      ${this.mode === "overview" ? this.overview(staleSettings) : this.picker(staleSettings)}
    </section>`;
  }

  get hasPanel() {
    return this.mode !== "list" && this.data !== null;
  }

  private get unavailable() {
    return this.catalog.value?.status === "failed" || this.data?.available === null;
  }

  private overview(staleSettings: boolean) {
    const { selected, missing, testable } = overviewSelection(this.data, this.unavailable || staleSettings);
    const result = this.checkResult(selected);
    const status = checkStatus(this.checking, testable, result);
    return html`<p class="quiet">Built in to this installation: no key and nothing to restart. Your engine selection
      only affects your searches, not which model communities are searched.</p>
      <dl class="projects-settings-summary">
        <dt class="projects-settings-term">Status</dt>
          <dd class="projects-settings-description" role="status" data-state=${status.code}>${status.message}</dd>
        <dt class="projects-settings-term">Search engines</dt>
          <dd class="projects-settings-description">${selected.length ? selected.join(", ") : "None selected"}</dd>
      </dl>
      ${missing.length ? banner("missing_engines", `Review your search engines. No longer available: ${missing.join(", ")}.`) : nothing}
      ${this.catalogNotice()}${testNotice(result)}${this.saveNotice()}
      <p class="quiet">Every search is sent to each of these engines. A change applies to your next search.</p>
      ${this.overviewActions(selected, testable, result === "failed")}`;
  }

  private checkResult(selected: string[]) {
    if (!this.checking && this.checked?.selection === JSON.stringify(selected)) return this.checked.result;
    return undefined;
  }

  private overviewActions(selected: string[], testable: boolean, failed: boolean) {
    return html`<div class="projects-settings-actions">
      ${button(failed ? "Retry" : "Test connection", () => void this.test(selected), {
        variant: "secondary",
        disabled: !testable || this.checking,
      })}
      ${
        this.unavailable
          ? button("Try again", () => this.catalog.retry(), { variant: "secondary" })
          : button(selected.length ? "Change engines" : "Choose engines", () => this.go("picker"), {
              variant: "secondary",
              disabled: this.checking,
            })
      }
      ${button("Back to search providers", () => this.go("list"), { variant: "secondary" })}
    </div>`;
  }

  private picker(staleSettings: boolean) {
    const data = this.data;
    const available = data?.available ?? [];
    const selected = this.edited ?? data?.selected ?? [];
    // A reload can retire an engine while this picker is open.
    const chosen = available.filter((name) => selected.includes(name));
    const busy = this.saveState === "busy";
    const blocked = busy || !chosen.length || this.unavailable || staleSettings;
    const submit = (event: Event) => {
      event.preventDefault();
      if (!blocked) void this.save(chosen);
    };
    return html`<form class="projects-settings-form projects-settings-engine-form" @submit=${submit}>
      <p class="projects-settings-note">These are the general web engines this installation’s built-in search offers. Every search is sent to each
        engine you tick. Nothing else is used in place of an engine that stops answering.</p>
      ${this.catalogNotice()}
      ${data?.available && !this.unavailable ? this.options(data, chosen, busy || staleSettings) : nothing}
      ${this.saveNotice()}
      <p role="status">${chosen.length} selected. Save is off while nothing is ticked.</p>
      <div class="projects-settings-actions">
        ${button(busy ? "Saving…" : "Save", undefined, { type: "submit", disabled: blocked })}
        ${button("Cancel", () => this.go("overview"), { variant: "secondary", disabled: busy })}
        ${this.retryAction()}
      </div>
    </form>`;
  }

  private options(data: Engines, chosen: string[], disabled: boolean) {
    return engineOptions(data, chosen, disabled, (name, checked) => {
      this.edited = checked ? [...chosen, name] : chosen.filter((engine) => engine !== name);
      this.host.requestUpdate();
    });
  }

  private retryAction() {
    const label = this.saveState === "failed" ? "Reload engine list" : "Try again";
    return this.saveState === "failed" || this.unavailable
      ? button(label, () => this.catalog.retry(), { variant: "secondary" })
      : nothing;
  }

  private catalogNotice() {
    if (!this.catalog.value || this.catalog.value.status === "loading")
      return html`<p role="status">Loading SearXNG engines…</p>`;
    return this.unavailable
      ? banner("catalog_unavailable", "The engine list is unavailable. Your saved selection hasn’t changed.")
      : nothing;
  }

  private saveNotice() {
    if (this.saveState === "saved") return html`<p role="status" data-state="engines-saved">SearXNG engines saved.</p>`;
    if (this.saveState === "unread") return banner("engines_unread", "Engines were saved, but could not be reloaded.");
    return this.saveState === "failed"
      ? banner("save_failed", "Could not save SearXNG engines. Try saving again or reload the engine list.")
      : nothing;
  }

  private go(mode: Mode) {
    if (this.saveState === "busy") return;
    if (mode === "picker") this.saveState = "idle";
    this.edited = undefined;
    this.mode = mode;
    this.focusPending = true;
    this.host.requestUpdate();
  }

  private async save(chosen: string[]) {
    const { runtime, generation } = this;
    if (!runtime || this.saveState === "busy") return;
    this.saveState = "busy";
    this.host.requestUpdate();
    try {
      const outcome = await runtime.mutate(saveEngines, chosen);
      if (generation !== this.generation) return;
      this.saveState = outcome.state === "fresh" ? "saved" : "unread";
      this.checked = undefined;
      this.go("overview");
    } catch (error) {
      if (generation !== this.generation) return;
      this.editor.requireSignIn(error);
      this.saveState = "failed";
      this.host.requestUpdate();
    }
  }

  private async test(selected: string[]) {
    const { runtime, generation } = this;
    if (!runtime || this.checking) return;
    this.checking = true;
    this.host.requestUpdate();
    let result: CheckResult = "failed";
    try {
      result = await runtime.mutate(testEngines, undefined);
    } catch (error) {
      if (generation === this.generation) this.editor.requireSignIn(error);
    }
    if (generation !== this.generation) return;
    this.checked = { selection: JSON.stringify(selected), result };
    this.checking = false;
    this.host.requestUpdate();
  }
}
