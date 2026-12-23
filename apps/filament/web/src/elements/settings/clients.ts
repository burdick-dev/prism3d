import { html, type LitElement, nothing } from "lit";
import {
  areas,
  type Client,
  clientLine,
  clients,
  lostRegistration,
  type Registration,
  registration,
  revoke,
  scopeLine,
  signInFirst,
  unread,
} from "../../settings/clients";
import { Refusal, unchanged, unconfirmed } from "../../settings/transport";
import {
  actions,
  alert,
  button,
  Card,
  CardRead,
  card,
  copyable,
  data,
  failure,
  field,
  formData,
  row,
  status,
  submit,
  value,
} from "./card";
import { confirm, syncDialogs } from "./confirm";

export class ClientCard extends Card {
  private readonly read: CardRead<Client[]>;
  private adding = false;
  private closed = false;
  private revoking: Client | null = null;
  private secret: Registration | null = null;
  private secretAgainst: Client[] | undefined;
  private copied = "";
  private notice: string | null = null;

  constructor(host: LitElement) {
    super(host);
    this.read = new CardRead(host, clients);
  }

  private get allowed() {
    return this.context?.session.access.role === "admin";
  }

  private get managed() {
    return this.allowed && (!this.context?.standaloneFilament || this.context.policy === "required");
  }

  protected bind() {
    this.read.bind(this.managed ? this.runtime : undefined);
    if (!this.managed) this.reset();
    const current = this.read.value;
    if (current?.status === "signed-out" || current?.status === "not-installed") this.reset();
    if (current?.status === "failed" && current.error instanceof Refusal) {
      if ([401, 403, 404].includes(current.error.status)) this.secret = null;
    }
    const secret = this.secret;
    if (
      secret &&
      current?.status === "ready" &&
      current.data !== this.secretAgainst &&
      !current.data.some(({ id }) => id === secret.id)
    )
      this.secret = null;
  }

  protected reset() {
    this.adding = false;
    this.closed = false;
    this.revoking = null;
    this.secret = null;
    this.secretAgainst = undefined;
    this.copied = "";
    this.notice = null;
  }

  get readError() {
    return failure(this.read.value);
  }

  get available() {
    return (
      this.allowed &&
      (!this.managed ||
        this.context?.standaloneFilament ||
        (this.read.value?.status !== "not-installed" &&
          !(this.readError instanceof Refusal && this.readError.status === 404)))
    );
  }

  render() {
    if (!this.available) return nothing;
    const standalone = this.context?.standaloneFilament;
    const intro = standalone
      ? "Give each integration its own credentials and only the permissions it needs."
      : "Programs such as Home Assistant or a scale reach your spools with a client's id and secret. A client belongs to the workshop: anyone here can revoke it.";
    return card("Filament API clients", "Workshop", this.body(), intro);
  }

  private signInFirst() {
    if (this.context?.ingressPath) return alert(unread);
    return html`<p class="filament-settings-quiet">${
      this.context?.standaloneFilament
        ? "API clients need sign-in. Turn on Require sign-in in Settings → General, then register clients here."
        : signInFirst
    }</p>`;
  }

  private body() {
    if (!this.managed) return this.waitForPolicy();
    const error = this.readError;
    if (this.closed || (error instanceof Refusal && error.status === 403)) return this.signInFirst();
    const entries = data(this.read.value);
    return html`
      ${error ? alert(entries ? "API clients may be out of date. Reload to try again." : unread) : nothing}
      ${this.revoking ? nothing : alert(this.notice)}
      ${
        entries?.length
          ? html`<div class="filament-settings-rows">${entries.map((client) =>
              row(
                client.name,
                scopeLine(client.scopes),
                clientLine(client),
                button(
                  "Revoke",
                  () => {
                    this.revoking = client;
                    this.notice = null;
                    this.update();
                  },
                  { secondary: true, disabled: this.busy, name: `Revoke ${client.name}` },
                ),
              ),
            )}</div>`
          : nothing
      }
      ${this.secret ? this.shown(this.secret) : entries ? this.registering() : nothing}
      ${entries && this.revoking ? this.confirmRevoke(this.revoking) : nothing}
    `;
  }

  private waitForPolicy() {
    if (this.context?.policy === "open") return this.signInFirst();
    if (this.context?.policy === "unavailable")
      return alert("Could not check whether sign-in is required. Reload to try again.");
    return status("Checking sign-in settings…");
  }

  private registering() {
    if (!this.adding)
      return actions(
        button(
          "Register a client",
          () => {
            this.adding = true;
            this.notice = null;
            this.update();
          },
          { disabled: this.busy },
        ),
      );
    return html`<form @submit=${(event: SubmitEvent) => this.register(event)}>
      <div class="filament-settings-fields">
        ${field("name", "Name", 80)}
        <fieldset class="filament-settings-permissions">
          <legend class="filament-settings-name">What it may do</legend>
          <ul class="filament-settings-list">
            ${areas.map(
              (area) => html`<li class="filament-settings-area">
              <div class="filament-settings-area-description">
                <p class="filament-settings-name">${area.name}</p><p class="filament-settings-quiet">${area.what}</p>
              </div>
              ${tick(area, "read")}
              ${area.write ? tick(area, "write") : nothing}
            </li>`,
            )}
          </ul>
        </fieldset>
      </div>
      ${actions(
        submit("Register", this.busy),
        button(
          "Cancel",
          () => {
            this.adding = false;
            this.notice = null;
            this.update();
          },
          { secondary: true, disabled: this.busy },
        ),
      )}
    </form>`;
  }

  private register(event: SubmitEvent) {
    const form = formData(event);
    const name = value(form, "name");
    const scopes = form.getAll("scope").map(String);
    this.notice = !name ? "Give the client a name." : !scopes.length ? "Choose what the client may do." : null;
    this.update();
    if (this.notice) return;
    let secret: Registration | null = null;
    void this.write(
      (runtime) =>
        runtime.mutate(
          registration((shown) => {
            secret = shown;
          }),
          { name, scopes },
        ),
      (outcome) => {
        this.adding = false;
        this.secret = secret;
        this.secretAgainst = outcome.at === "saved" && !outcome.list ? data(this.read.value) : undefined;
        secret = null;
        this.copied = "";
        this.notice = outcome.at === "lost" ? lostRegistration : (outcome.notice ?? null);
      },
      (error) => this.refused(error),
    ).finally(() => {
      secret = null;
    });
  }

  private refused(error: unknown) {
    if (error instanceof Refusal && error.status === 403) {
      this.reset();
      this.closed = true;
    } else this.notice = error instanceof Refusal ? error.message : unchanged;
  }

  private shown(secret: Registration) {
    const report = (notice: string) => {
      if (this.secret !== secret) return;
      this.copied = notice;
      this.update();
    };
    return html`
      <div class="filament-settings-well" role="status">
        <p>Copy these into ${secret.name} now. The secret is not shown again; if it is lost, revoke the client and register it again.</p>
        ${copyable("Client id", secret.id, report)}
        ${copyable("Secret", secret.secret, report)}
        ${
          this.context?.ingressPath
            ? html`<p>Use the integration address configured by your administrator for tokens, not the Home Assistant sidebar address.</p>`
            : copyable("Token address", `${this.context?.returnUrl.origin}/api/filament/v1/token`, report)
        }
        <p class="filament-settings-quiet" aria-live="polite">${this.copied}</p>
      </div>
      ${actions(
        button("Done", () => {
          this.secret = null;
          this.update();
        }),
      )}
    `;
  }

  private confirmRevoke(client: Client) {
    const close = () => {
      syncDialogs(this.host, false);
      this.revoking = null;
      this.notice = null;
      this.update();
    };
    return confirm(
      `Revoke ${client.name}?`,
      "It stops working at once: its token ends and it can't get another. To connect it again, register a new client and give it the new secret.",
      "Revoke",
      "Revoking…",
      this.notice,
      this.busy,
      close,
      () => {
        this.notice = null;
        void this.write(
          (runtime) => runtime.mutate(revoke, client.id),
          (result) => {
            if (result === "lost") this.notice = unconfirmed;
            else {
              close();
              if (result === "closed") {
                this.reset();
                this.closed = true;
              }
            }
          },
          (error) => this.refused(error),
        );
      },
    );
  }
}

function tick(area: (typeof areas)[number], access: "read" | "write") {
  return html`<label class="filament-settings-tick">
    <input class="filament-settings-checkbox" type="checkbox" name="scope" aria-label=${`${area.name}: ${access}`} value=${`${area.key}:${access}`} />
    ${access === "read" ? "Read" : "Write"}
  </label>`;
}
