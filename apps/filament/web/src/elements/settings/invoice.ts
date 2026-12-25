import type { ReadValue } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import {
  type Change,
  type Choices,
  choices,
  connectionProblem,
  kindLabel,
  type Model,
  type Provider,
  providers,
  type Role,
  saveChoices,
  unreadChoices,
  unreadProviders,
  unsaved,
} from "../../settings/invoice";
import { Refusal } from "../../settings/transport";
import { actions, alert, button, Card, CardRead, card, data, failure, status } from "./card";
import { chooser, type GeneralLink, ModelLists } from "./model-lists";

export class InvoiceCard extends Card {
  private readonly choices: CardRead<Choices>;
  private readonly providers: CardRead<{ providers: Provider[]; keeps_keys: boolean }>;
  private readonly listings: ModelLists;
  private choosing: Role | null = null;
  private notice: string | null = null;

  constructor(host: LitElement) {
    super(host);
    this.choices = new CardRead(host, choices);
    this.providers = new CardRead(host, providers);
    this.listings = new ModelLists(host);
  }

  get available() {
    return Boolean(this.context?.invoiceAi);
  }

  protected bind() {
    const runtime = this.available && this.context?.visible ? this.runtime : undefined;
    this.choices.bind(runtime);
    this.providers.bind(runtime);
    const choices = data(this.choices.value);
    const providers = data(this.providers.value)?.providers;
    const wanted =
      providers?.length && choices
        ? this.choosing
          ? providers.map(({ id }) => id)
          : [choices.preferred, choices.backup].flatMap((choice) => (choice ? [choice.provider] : []))
        : [];
    this.listings.bind(runtime, wanted);
  }

  protected reset() {
    this.choosing = null;
    this.notice = null;
  }

  render() {
    if (!this.available) return nothing;
    const error = this.readError();
    const signedOut =
      (error instanceof Refusal && error.status === 401 && !this.context?.ingressPath) ||
      this.choices.value?.status === "signed-out";
    return card(
      "invoice-reading",
      this.context?.standaloneFilament ? "Invoice reading" : "Model for reading invoices",
      signedOut ? null : "Your profile",
      signedOut ? this.signedOut() : this.body(error),
      undefined,
      "Invoice reading",
    );
  }

  private readError() {
    return failure(this.choices.value) ?? failure(this.providers.value);
  }

  private retry() {
    if (failure(this.choices.value)) this.choices.retry();
    if (failure(this.providers.value)) this.providers.retry();
  }

  private body(error: Error | undefined) {
    const choices = data(this.choices.value);
    const roster = data(this.providers.value);
    if (!choices || !roster) {
      if (error)
        return html`<div class="filament-settings-panel">
        ${alert(error instanceof Refusal ? error.message : failure(this.choices.value) ? unreadChoices : unreadProviders)}
        ${button("Retry", () => this.retry(), { secondary: true })}
      </div>`;
      if (this.providers.value?.status === "not-installed") return alert(unreadProviders);
      return status("Loading your model choice…");
    }
    return html`
      ${error ? html`${alert("Invoice settings may be out of date.")}${button("Retry", () => this.retry(), { secondary: true })}` : nothing}
      ${this.selection(choices, roster.providers)}
    `;
  }

  private signedOut() {
    return html`<div class="filament-settings-panel">
      <h3 class="filament-settings-title">Sign in to choose a model</h3>
      <p>Sign in with your profile to choose the model that reads your invoices. The choice belongs to your profile.</p>
      ${this.loginHref ? actions(html`<a class="filament-settings-primary" href=${this.loginHref}>Sign in</a>`) : nothing}
    </div>`;
  }

  private readonly general: GeneralLink = (className, content) => {
    const href = `${this.context?.ingressPath ?? ""}/settings#ai-providers`;
    return html`<a class=${className} href=${href} @click=${(event: MouseEvent) => {
      if (
        event.defaultPrevented ||
        event.button !== 0 ||
        event.metaKey ||
        event.ctrlKey ||
        event.shiftKey ||
        event.altKey
      )
        return;
      event.preventDefault();
      this.context?.navigate(href);
    }}>${content}</a>`;
  };

  private selection(choices: Choices, providers: Provider[]) {
    if (!providers.length)
      return html`<div class="filament-settings-panel">
      <h3 class="filament-settings-title">No provider you can use</h3>
      <p>Bambu Lab and Prusa invoices are read without AI. Photos and unrecognized documents need a provider of your
         own or a shared local service. Nobody else’s provider or plan is used for you. Connect a provider in General settings.</p>
      ${actions(this.general("filament-settings-primary", "Connect a provider"))}
    </div>`;
    const role = this.choosing;
    if (role)
      return chooser({
        role,
        choices,
        providers,
        listings: this.listings,
        busy: this.busy,
        notice: this.notice,
        onPick: (pick) => this.save({ [role]: pick }),
        onCancel: () => this.choose(null),
        general: this.general,
      });
    if (!choices.preferred)
      return html`<div class="filament-settings-panel">
      <h3 class="filament-settings-title">No model chosen</h3>
      <button type="button" class="filament-settings-model" disabled>
        <span>Backup model</span><span>Choose a preferred model first</span>
      </button>
      <p>Choose which model reads your invoices. A backup model can be added once a preferred model is chosen.</p>
      ${actions(button("Choose a model", () => this.choose("preferred")))}
    </div>`;
    const preferred = this.chosenRow("Preferred model", "preferred", choices.preferred);
    const backup = this.chosenRow("Backup model", "backup", choices.backup);
    return html`<div class="filament-settings-panel">
      ${alert(this.notice)}
      <ul class="filament-settings-list" aria-label="Invoice models"><li>${preferred.row}</li><li>${backup.row}</li></ul>
      ${about(choices.backup !== null, preferred.gone, backup.gone)}
      ${actions(
        choices.backup
          ? button("Remove backup", () => this.save({ backup: null }), { disabled: this.busy })
          : button("Add a backup model", () => this.choose("backup"), { disabled: this.busy }),
      )}
    </div>`;
  }

  private choose(role: Role | null) {
    this.choosing = role;
    this.notice = null;
    this.update();
  }

  private save(change: Change) {
    this.notice = null;
    void this.write(
      (runtime) => runtime.mutate(saveChoices, change),
      () => this.choose(null),
      (error) => {
        this.notice = error instanceof Refusal ? error.message : unsaved;
      },
    );
  }

  private chosenRow(label: string, role: Role, choice: Choices[Role]) {
    const listing = choice ? this.listings.get(choice.provider) : undefined;
    const { detail, gone } = chosenModel(choice, listing);
    return {
      gone,
      row: html`<button type="button" class="filament-settings-model" data-chosen=${choice?.model ?? "none"}
        ?disabled=${this.busy} @click=${() => this.choose(role)}>
        <span>${label} ›</span>
        <span class=${gone ? "filament-settings-model-error" : "filament-settings-quiet"}>${detail}</span>
      </button>`,
    };
  }
}

function chosenModel(choice: Choices[Role], listing: ReadValue<Model[]> | undefined) {
  if (!choice) return { detail: "None · Optional", gone: false };
  if (listing?.status === "failed" && connectionProblem(listing.error).manage) {
    return { detail: `${choice.model} · Connection unavailable · Choose another`, gone: true };
  }
  if (listing?.status !== "ready") return { detail: choice.model, gone: false };
  const model = listing.data.find(({ id }) => id === choice.model);
  if (model) return { detail: model.name, gone: false };
  return {
    detail: `${choice.model} · ${kindLabel[choice.kind]} no longer lists this model · Choose another`,
    gone: true,
  };
}

const reads =
  "Bambu Lab and Prusa invoices are still read without AI. The backup is used automatically whenever the preferred model fails, and the import says which model read it.";

function unavailable(consequence: "ai_unavailable" | "uses_backup" | "no_backup", advice: string) {
  return html`<p role="status" data-consequence=${consequence}>${advice}</p>`;
}

function about(hasBackup: boolean, preferredGone: boolean, backupGone: boolean) {
  if (preferredGone && backupGone)
    return unavailable(
      "ai_unavailable",
      "Neither model can be used right now, so invoices that need AI can’t be read. Choose another preferred model, or another backup.",
    );
  if (preferredGone && hasBackup)
    return unavailable(
      "uses_backup",
      "Your preferred model can’t be used right now, so imports use the backup and say why. Choose another preferred model, or clear it to make the backup your preferred model.",
    );
  if (preferredGone)
    return unavailable(
      "ai_unavailable",
      "Your preferred model can’t be used right now, so invoices that need AI can’t be read. Choose another preferred model.",
    );
  if (backupGone)
    return unavailable(
      "no_backup",
      "Your backup model can’t be used right now, so there is nothing to fall back on if the preferred model fails. Choose another backup, or remove it.",
    );
  if (hasBackup)
    return html`<p>The preferred model reads photos and unrecognized documents. The backup is there for when the preferred model
      can't be used. ${reads} If you clear the preferred model, the backup becomes the preferred one.</p>`;
  return html`<p>Used for photos and unrecognized documents. You can add a backup model for when the preferred one can't be
    used. ${reads}</p>`;
}
