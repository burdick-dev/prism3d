import { html, type LitElement, nothing } from "lit";
import { ProjectsDialog } from "../dialog";
import { banner, button, field } from "../ui";
import type { SearchProvider, SettingsAction } from "./api";
import type { DiscoverEditor } from "./editor";
import { type CheckResult, checkedTime, checkNotice, failureReason, providerLinks } from "./hosted-status";

type Mode = "Manage" | "Edit" | "Add" | "Remove";
type Draft = {
  id: string;
  revision: string;
  mode: Mode;
  key: string | null;
  checking: boolean;
  result?: CheckResult;
};

type Connection = { provider: SearchProvider; vault: boolean };

export class HostedProviders {
  private readonly dialog: ProjectsDialog;
  private draft: Draft | undefined;
  private focus: { heading: string; initialFocus?: string } | undefined;

  constructor(
    private readonly host: LitElement,
    private readonly editor: DiscoverEditor,
  ) {
    this.dialog = new ProjectsDialog(host);
  }

  sync(visible: boolean) {
    this.dialog.sync(visible, this.focus);
  }

  reset() {
    this.draft = undefined;
  }

  row({ provider, vault }: Connection, stale: boolean) {
    const saved = isSaved(provider);
    return html`<fieldset class="projects-settings-connection" aria-label=${provider.name}>
      <div><strong class="projects-settings-connection-name" tabindex="-1" data-provider-heading=${provider.id}>${provider.name}</strong>
        <p class="projects-settings-connection-detail" data-outdated=${stale}>${saved ? this.status(provider, vault, stale) : "Not added"}</p></div>
      ${button(saved ? "Manage" : "Add", () => this.open(provider), {
        disabled: this.editor.busy || stale || (!saved && !vault),
        variant: "secondary",
      })}
    </fieldset>`;
  }

  open(provider: SearchProvider) {
    if (this.editor.busy) return;
    this.editor.clear();
    const saved = isSaved(provider);
    this.draft = {
      id: provider.id,
      revision: provider.connection_revision,
      mode: saved ? "Manage" : "Add",
      key: saved ? null : "",
      checking: false,
    };
    this.host.requestUpdate();
  }

  renderDialog(providers: SearchProvider[], vault: boolean, stale: boolean) {
    const { draft } = this;
    const provider = draft && matchingProvider(providers, draft);
    if (!draft || !provider || stale) {
      this.draft = undefined;
      this.focus = undefined;
      return nothing;
    }
    this.focus = providerDialogFocus(draft, provider);
    const feedback = this.editor.feedback;
    return this.dialog.render({
      ...this.focus,
      busy: this.editor.busy || draft.checking,
      className: "projects-settings-provider-dialog",
      cancel: () => this.close(),
      fallbackFocus: () => this.headingElement(draft.id),
      body: html`${this.dialogBody({ provider, vault }, draft)}
        ${feedback?.kind === "provider-error" ? banner(feedback.code, feedback.message) : nothing}`,
    });
  }

  private headingElement(provider: string) {
    return (
      [...this.host.querySelectorAll<HTMLElement>("[data-provider-heading]")].find(
        (element) => element.dataset["providerHeading"] === provider,
      ) ?? null
    );
  }

  private dialogBody({ provider, vault }: Connection, draft: Draft) {
    switch (draft.mode) {
      case "Manage":
        return this.summary({ provider, vault }, draft);
      case "Remove":
        return this.removal(provider, draft);
      default:
        return this.keyForm(provider, draft);
    }
  }

  private summary({ provider, vault }: Connection, draft: Draft) {
    const reason = failureReason(provider, vault);
    const busy = draft.checking || this.editor.busy;
    return html`
      <p>Testing, replacing or removing this connection won’t change your other providers. Saved keys are never shown.</p>
      <dl class="projects-settings-summary">
        <dt class="projects-settings-term">Status</dt><dd class="projects-settings-description" role="status">${this.status(provider, vault, false, true)}</dd>
        <dt class="projects-settings-term">Provider</dt><dd class="projects-settings-description">${provider.name}</dd>
      </dl>
      ${draft.checking ? nothing : checkNotice(draft.result, reason)}
      <div class="projects-settings-actions">
        ${button("Test connection", () => void this.check(draft), {
          variant: "secondary",
          disabled: busy || !vault || provider.key_needs_replacement,
        })}
        ${button("Edit connection", () => this.mode(draft, "Edit"), {
          variant: reason ? "primary" : "secondary",
          disabled: busy || !vault,
        })}
        ${button("Close", () => this.close(), { variant: "secondary", disabled: busy })}
      </div>
      ${button("Remove key", () => this.mode(draft, "Remove"), { variant: "link", disabled: busy })}`;
  }

  private removal(provider: SearchProvider, draft: Draft) {
    const disabled = this.editor.busy;
    return html`<p>Remove the ${provider.name} key from your profile? Discover won’t use this provider until you add it
      again. Other connections and communities won’t change.</p>
      <div class="projects-settings-actions">
        ${button("Cancel", () => this.close(), { variant: "secondary", disabled })}
        ${button(
          "Remove",
          () =>
            void this.save(draft, {
              action: "remove_provider",
              provider: provider.id,
              connection_revision: draft.revision,
            }),
          { variant: "danger", disabled },
        )}
      </div>`;
  }

  private keyForm(provider: SearchProvider, draft: Draft) {
    const { busy } = this.editor;
    const key = draft.key?.trim();
    const submit = (event: Event) => {
      event.preventDefault();
      if (!busy && key) void this.save(draft, { action: "save_provider", provider: provider.id, api_key: key });
    };
    return html`<form class="projects-settings-form projects-settings-discover-key-form" @submit=${submit}>
      <p class="projects-settings-note">Discover sends your search queries to ${provider.name} only when you choose it. Usage charges may apply.</p>
      ${
        draft.key === null
          ? html`<p>Your saved key will be kept unless a replacement passes the test.</p>`
          : html`${field("API key", draft.key, (value) => this.setKey(draft, value), {
              type: "password",
              autocomplete: "new-password",
              required: true,
              disabled: busy,
              hint: "Prism3D tests the key before saving it. Keys are encrypted on the server and never shown again.",
            })}${providerLinks(provider)}`
      }
      ${
        isSaved(provider)
          ? button(
              draft.key === null ? "Replace key" : "Keep saved key",
              () => this.setKey(draft, draft.key === null ? "" : null),
              { variant: "link", disabled: busy },
            )
          : nothing
      }
      <div class="projects-settings-actions">
        ${button("Cancel", () => this.close(), { variant: "secondary", disabled: busy })}
        ${button(busy ? "Checking…" : "Test and save", undefined, { type: "submit", disabled: busy || !key })}
      </div>
    </form>`;
  }

  private status(provider: SearchProvider, vault: boolean, stale = false, inDialog = false) {
    if (this.draft?.id === provider.id && this.draft.checking) return "Checking…";
    if (stale) return "Saved · Status may be out of date";
    if (!vault) return "Hosted search unavailable";
    if (provider.key_needs_replacement) return "Not connected · Replace key";
    if (provider.checked_at === null) return "Saved · Not checked yet";
    return html`${
      provider.connection_error
        ? html`<span class="projects-settings-check failed ${inDialog ? "status-mark" : ""}" data-state="disconnected">Not connected</span>`
        : html`<span class="projects-settings-check ${inDialog ? "status-mark" : ""}" data-state="connected">Connected</span>`
    }${checkedTime(provider.checked_at, !inDialog)}`;
  }

  private mode(draft: Draft, mode: Mode) {
    draft.mode = mode;
    this.editor.clear();
  }

  private setKey(draft: Draft, value: string | null) {
    draft.key = value;
    this.editor.clear();
  }

  private close() {
    this.reset();
    this.editor.clear();
  }

  private async save(draft: Draft, change: SettingsAction) {
    if ((await this.editor.save(change)) && draft === this.draft) {
      this.reset();
      this.host.requestUpdate();
    }
  }

  private async check(draft: Draft) {
    if (draft.checking || this.editor.busy) return;
    draft.checking = true;
    delete draft.result;
    const outcome = await this.editor.check(draft.id);
    if (draft !== this.draft) return;
    draft.checking = false;
    if (outcome?.status === "conflict" || outcome?.latest?.state === "unread") this.reset();
    else if (outcome) draft.result = outcome.status;
    this.host.requestUpdate();
  }
}

function matchingProvider(providers: SearchProvider[], { id, revision }: Draft) {
  return providers.find((provider) => provider.id === id && provider.connection_revision === revision);
}

function providerDialogFocus({ mode, key }: Draft, provider: SearchProvider) {
  const heading = `${mode} ${provider.name}`;
  return (mode === "Edit" || mode === "Add") && key !== null
    ? { heading, initialFocus: 'input[type="password"]' }
    : { heading };
}

function isSaved(provider: SearchProvider) {
  return provider.has_api_key || provider.key_needs_replacement;
}
