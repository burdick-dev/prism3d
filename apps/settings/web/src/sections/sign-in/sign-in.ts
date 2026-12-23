import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { needPasskeys, policy, type Read, requireText, savePolicy } from "./policy";
import { LocalSettingsSection, type SectionSession, SettingsReadError, signIn } from "./session";

const unread = "The sign-in settings could not be read.";
const unchanged = "Sign-in could not be changed.";
type Notice = "conflict" | "failed";
type PolicyRead = ResourceController<Read>["value"];

export class SettingsSignIn extends LocalSettingsSection {
  private readonly policy = new ResourceController<Read>(this);
  private lease: SectionSession | undefined;
  private lastPolicy: SectionContext["policy"] | undefined;
  private busy = false;
  private notice: Notice | undefined;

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
    if (settings.standaloneFilament) {
      const next = publishedPolicy(value);
      if (next !== this.lastPolicy) {
        this.lastPolicy = next;
        settings.reportPolicy(next);
      }
    }
    if (expired(value)) signIn(this.ownerDocument, settings);
  }

  private async toggle(read: Read) {
    const lease = this.toggleLease(read);
    if (!lease) return;
    this.busy = true;
    this.notice = undefined;
    this.requestUpdate();
    const result = await lease.runtime.mutate(savePolicy, read).catch(() => "failed" as const);
    if (lease !== this.lease || !this.isCurrent(lease)) return;
    this.finishToggle(result);
  }

  private toggleLease(read: Read) {
    if (this.busy || !canToggle(read) || !this.isCurrent(this.lease)) return undefined;
    return this.lease;
  }

  private finishToggle(result: Awaited<ReturnType<typeof savePolicy.write>>) {
    this.busy = false;
    if (result === "unauthorized" && this.settings) signIn(this.ownerDocument, this.settings);
    if (result === "failed" || result === "conflict") this.notice = result;
    this.requestUpdate();
  }

  protected override render() {
    if (!this.settings || !this.lease) return nothing;
    const standalone = this.settings.standaloneFilament;
    const value = this.policy.value;
    const read = visiblePolicy(value);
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
        ${readWarning(value)}
        ${toggleNotice(this.notice)}
        ${read ? this.rows(read, standalone) : nothing}
      </section>`;
  }

  private rows(read: Read, standalone: boolean) {
    const directory = "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/";
    return html`<div class="providers settings-page-sign-in-rows">
      <article class="provider settings-page-sign-in-row">
        <div><p class="provider-name">Require sign-in</p><p>${requireText(read, standalone)}</p></div>
        <button type="button" class="switch" role="switch" aria-label="Require sign-in"
          aria-checked=${read.required ? "true" : "false"} ?disabled=${this.busy || !canToggle(read)}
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

function canToggle({ required, passkeys }: Read) {
  return required || passkeys;
}

function expired(value: PolicyRead) {
  return value?.status === "failed" && value.error instanceof SettingsReadError && value.error.status === 401;
}

function visiblePolicy(value: PolicyRead) {
  if (value?.status === "ready") return value.data;
  if (value?.status === "failed" && !expired(value)) return value.data;
  return undefined;
}

function readWarning(value: PolicyRead) {
  if (value?.status !== "failed" || expired(value)) return nothing;
  return html`<p role="alert" class="banner" data-code="unread">${unread}
    ${value.data ? "The settings below may be out of date." : ""}</p>`;
}

function toggleNotice(notice: Notice | undefined) {
  return notice
    ? html`<p role="alert" class="banner" data-code=${notice}>
    ${notice === "conflict" ? needPasskeys : unchanged}</p>`
    : nothing;
}

function publishedPolicy(value: PolicyRead): SectionContext["policy"] {
  if (value?.status === "ready") return value.data.required ? "required" : "open";
  return value === undefined || value.status === "loading" ? "loading" : "unavailable";
}

customElements.define("settings-sign-in", SettingsSignIn);
