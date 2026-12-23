import type { BrowserRuntime, ReadValue } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing, type ReactiveController } from "lit";
import {
  type Choices,
  connectionProblem,
  kindLabel,
  type Model,
  models,
  type Pick,
  type Provider,
  type Role,
} from "../../settings/invoice";
import { actions, alert, button, data, status } from "./card";

type Read = {
  watch?: ReturnType<BrowserRuntime["watch"]>;
  value?: ReadValue<Model[]>;
};

/** Discover each provider independently; a slow or refused provider does not define the others. */
export class ModelLists implements ReactiveController {
  private runtime: BrowserRuntime | undefined;
  private readonly reads = new Map<string, Read>();

  constructor(private readonly host: LitElement) {
    host.addController(this);
  }

  hostDisconnected() {
    this.bind(undefined, []);
  }

  bind(runtime: BrowserRuntime | undefined, ids: string[]) {
    const wanted = new Set(ids);
    for (const [id, read] of this.reads) {
      if (this.runtime === runtime && wanted.has(id)) continue;
      read.watch?.unsubscribe();
      this.reads.delete(id);
    }
    this.runtime = runtime;
    if (!runtime) return;
    for (const id of wanted) {
      if (this.reads.has(id)) continue;
      const read: Read = {};
      this.reads.set(id, read);
      read.watch = runtime.watch(models(id), (value) => {
        read.value = value;
        this.host.requestUpdate();
      });
    }
  }

  get(id: string) {
    return this.reads.get(id)?.value;
  }

  retry(id: string) {
    this.reads.get(id)?.watch?.retry();
  }
}

export type GeneralLink = (className: string, content: string | ReturnType<typeof html>) => ReturnType<typeof html>;

type Chooser = {
  role: Role;
  choices: Choices;
  providers: Provider[];
  listings: ModelLists;
  busy: boolean;
  notice: string | null;
  onPick: (pick: Pick | null) => void;
  onCancel: () => void;
  general: GeneralLink;
};

export function chooser(args: Chooser) {
  const { role, providers, listings, busy, notice, onCancel } = args;
  const reading = providers.some(({ id }) => (listings.get(id)?.status ?? "loading") === "loading");
  return html`<div class="filament-settings-panel">
    <p class="filament-settings-eyebrow">${role === "preferred" ? "Preferred" : "Backup"} model for reading invoices</p>
    ${alert(notice)}
    ${reading ? status("Getting models from your providers and the shared local service…") : groups(args)}
    ${actions(button("Cancel", onCancel, { secondary: true, disabled: busy }))}
  </div>`;
}

function groups(args: Chooser) {
  const { providers, listings } = args;
  const count = providers.reduce((total, { id }) => total + (data(listings.get(id))?.length ?? 0), 0);
  const failed = providers.filter(({ id }) => listings.get(id)?.status === "failed").length;
  return html`
    <h3 class="filament-settings-title">Models from your providers</h3>
    <p class="filament-settings-quiet">
      Your providers and the shared local service · ${count} ${count === 1 ? "model" : "models"}${
        failed ? ` · ${failed} ${failed === 1 ? "provider" : "providers"} could not be read` : ""
      }
    </p>
    <p>This is the list your own providers and the shared local service give. Nobody else’s providers appear here.
       The list isn’t sorted or filtered by what a model can do.</p>
    ${noneRow(args)}
    ${providers.map((provider) => group(provider, args))}
    <p class="filament-settings-quiet">If a chosen model turns out not to read images, the invoice import says so and lets you choose a different one.</p>
  `;
}

function noneRow({ role, choices, listings, busy, onPick }: Chooser) {
  if (role === "preferred" && !choices.preferred) return nothing;
  const backup = choices.backup;
  const promotes =
    role === "preferred" && backup
      ? (data(listings.get(backup.provider))?.find(({ id }) => id === backup.model)?.name ?? backup.model)
      : undefined;
  const label = role === "backup" ? "No backup" : "No preferred model";
  const detail =
    role === "backup"
      ? "Use the preferred model only"
      : promotes
        ? `Your backup, ${promotes}, becomes the preferred model`
        : "Invoices are not read with AI until you choose one";
  return html`<button type="button" class="filament-settings-model" data-promotes=${promotes ?? nothing}
    ?disabled=${busy} @click=${() => onPick(null)}>
    <span>${label} ›</span><span class="filament-settings-quiet">${detail}</span>
  </button>`;
}

function group(provider: Provider, args: Chooser) {
  const { listings } = args;
  const listing = listings.get(provider.id);
  const problem = listing?.status === "failed" ? connectionProblem(listing.error) : undefined;
  const name = kindLabel[provider.kind];
  return html`<section class="filament-settings-model-group" aria-label=${provider.address ? `${name} · ${provider.address}` : name}
    data-unlisted=${problem?.reason ?? nothing}>
    <p class="filament-settings-eyebrow">${name} · ${provider.shared ? "Shared local service" : "Your provider"}</p>
    ${provider.address ? html`<p class="filament-settings-quiet">${provider.address}</p>` : nothing}
    ${groupContents(provider, args, data(listing), problem)}
  </section>`;
}

function groupContents(
  provider: Provider,
  args: Chooser,
  last: Model[] | undefined,
  problem: ReturnType<typeof connectionProblem> | undefined,
) {
  if (problem?.manage)
    return args.general(
      "filament-settings-model",
      html`<span>Manage provider ›</span><span class="filament-settings-model-error">${problem.manage}</span>`,
    );
  return html`
    ${problem ? modelRetry(provider, args, Boolean(last)) : nothing}
    ${
      last
        ? html`<ul class="filament-settings-list">
      ${last.map((model) => html`<li>${modelRow(provider.id, model, args)}</li>`)}
    </ul>`
        : nothing
    }
  `;
}

function modelRetry(provider: Provider, { busy, listings }: Chooser, stale: boolean) {
  const name = kindLabel[provider.kind];
  const detail = stale
    ? `Could not refresh the models listed by ${name}.`
    : `Could not reach ${name}, so its models are not listed.`;
  return html`<button type="button" class="filament-settings-model" ?disabled=${busy} @click=${() => listings.retry(provider.id)}>
    <span>Try again ›</span>
    <span class="filament-settings-model-error">${detail}</span>
  </button>`;
}

function modelRow(provider: string, model: Model, { role, choices, busy, onPick }: Chooser) {
  const other = role === "preferred" ? "backup" : "preferred";
  const on = (choice: Pick | null) => choice?.provider === provider && choice.model === model.id;
  const taken = on(choices[other]);
  const current = on(choices[role]);
  return html`<button type="button" class="filament-settings-model" data-taken=${taken ? other : nothing}
    aria-current=${current ? "true" : nothing}
    ?disabled=${taken || busy} @click=${() => onPick({ provider, model: model.id })}>
    <span>${model.name}${taken ? "" : " ›"}</span>
    <span class="filament-settings-quiet">${taken ? `Already your ${other} model` : model.id}${current ? " · Current" : ""}</span>
  </button>`;
}
