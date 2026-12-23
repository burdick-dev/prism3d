import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { needPasskeys, policy, type Read, requireText, savePolicy } from "./policy";
import { LocalSettingsSection, type SectionSession, SettingsReadError, signIn } from "./session";

const unread = "The sign-in settings could not be read.";
const unchanged = "Sign-in could not be changed.";

export class SettingsSignIn extends LocalSettingsSection {
  private readonly policy = new ResourceController<Read>(this);
  private lease: SectionSession | undefined;
  private lastPolicy: SectionContext["policy"] | undefined;
  private busy = false;
  private notice: "conflict" | "failed" | undefined;

  protected override willUpdate() {
    const lease = this.sectionSession(true);
    if (lease?.session === this.lease?.session) return;
    this.reset();
    this.lease = lease;
    this.policy.use(lease?.runtime, lease ? policy : undefined);
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.reset();
    this.policy.use(undefined, undefined);
  }

  private reset() {
    this.lease = undefined;
    this.lastPolicy = undefined;
    this.notice = undefined;
    this.busy = false;
  }

  protected override updated() {
    const { settings, lease } = this;
    if (!settings || !lease) return;
    const value = this.policy.value;
    const expired =
      value?.status === "failed" && value.error instanceof SettingsReadError && value.error.status === 401;
    if (settings.standaloneFilament) {
      const next = publishedPolicy(value);
      if (next !== this.lastPolicy) {
        this.lastPolicy = next;
        settings.reportPolicy(next);
      }
    }
    if (expired) signIn(this.ownerDocument, settings);
  }

  private async toggle(read: Read) {
    const lease = this.lease;
    if (!lease || this.busy || (!read.required && !read.passkeys) || !this.isCurrent(lease)) return;
    this.busy = true;
    this.notice = undefined;
    this.requestUpdate();
    const result = await lease.runtime.mutate(savePolicy, read).catch(() => "failed" as const);
    if (lease !== this.lease || !this.isCurrent(lease)) return;
    this.busy = false;
    if (result === "unauthorized" && this.settings) signIn(this.ownerDocument, this.settings);
    if (result === "failed" || result === "conflict") this.notice = result;
    this.requestUpdate();
  }

  protected override render() {
    if (!this.settings || !this.lease) return nothing;
    const standalone = this.settings.standaloneFilament;
    const value = this.policy.value;
    const expired =
      value?.status === "failed" && value.error instanceof SettingsReadError && value.error.status === 401;
    const read = !expired && (value?.status === "ready" || value?.status === "failed") ? value.data : undefined;
    return html`
      <section class="settings-page-card">
        <header class="section-head settings-page-card-head">
          <div class="settings-page-heading-row"><h2 class="settings-page-card-title">Sign-in</h2><span class="settings-page-scope">Workshop</span></div>
          <p>${
            standalone
              ? "With sign-in off, anyone who can reach Filament can view inventory. Guests cannot change stock."
              : "With sign-in off, anyone who can reach this workshop can view printers, cameras, history and filament inventory. Guests cannot operate equipment or change stock."
          }</p>
        </header>
        ${
          !expired && value?.status === "failed"
            ? html`<p role="alert" class="banner" data-code="unread">${unread}
              ${read ? "The settings below may be out of date." : ""}</p>`
            : nothing
        }
        ${
          this.notice
            ? html`<p role="alert" class="banner" data-code=${this.notice}>
              ${this.notice === "conflict" ? needPasskeys : unchanged}</p>`
            : nothing
        }
        ${read ? this.rows(read, standalone) : nothing}
      </section>`;
  }

  private rows(read: Read, standalone: boolean) {
    const directory = "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/";
    return html`<div class="providers settings-page-sign-in-rows">
      <article class="provider settings-page-sign-in-row">
        <div><p class="provider-name">Require sign-in</p><p>${requireText(read, standalone)}</p></div>
        <button type="button" class="switch" role="switch" aria-label="Require sign-in"
          aria-checked=${read.required ? "true" : "false"} ?disabled=${this.busy || (!read.required && !read.passkeys)}
          @click=${() => void this.toggle(read)}></button>
      </article>
      ${read.providers.map(
        ({ name, protocol }) => html`<article class="provider settings-page-sign-in-row settings-page-sign-in-divider">
        <div><p class="provider-name">${name}</p><p>${protocol === "oidc" ? "OIDC" : "OAuth"} · from the deployment's configuration</p></div>
      </article>`,
      )}
      <a class="settings-page-sign-in-guide" href=${directory + (standalone ? "filament-standalone.md" : "https-address.md")}>
        ${standalone ? "Give Filament an HTTPS address →" : "Give the workshop an https address →"}
      </a>
    </div>`;
  }
}

function publishedPolicy(value: ResourceController<Read>["value"]): SectionContext["policy"] {
  if (value?.status === "ready") return value.data.required ? "required" : "open";
  return value === undefined || value.status === "loading" ? "loading" : "unavailable";
}

customElements.define("settings-sign-in", SettingsSignIn);
