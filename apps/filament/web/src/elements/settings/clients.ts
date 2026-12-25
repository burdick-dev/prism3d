import { html, type LitElement, nothing } from "lit";
import {
  type Client,
  clients,
  lostRegistration,
  type Registration,
  registration,
  revoke,
  signInFirst,
  unread,
} from "../../settings/clients";
import { admissionLost, Refusal, unchanged, unconfirmed } from "../../settings/transport";
import { actions, alert, button, Card, CardRead, card, data, failure, formData, status, value } from "./card";
import { type CopyFeedback, clientRows, registrationForm, shownSecret } from "./client-templates";
import { confirm, syncDialogs } from "./confirm";

export class ClientCard extends Card {
  private readonly read: CardRead<Client[]>;
  private adding = false;
  private closed = false;
  private revoking: Client | null = null;
  private secret: Registration | null = null;
  private secretAgainst: Client[] | undefined;
  private copyFeedback: CopyFeedback | undefined;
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
    const managed = this.managed;
    this.read.bind(managed ? this.runtime : undefined);
    if (!managed || noRead(this.read.value?.status)) return this.reset();
    this.forgetUnavailableSecret();
  }

  private forgetUnavailableSecret() {
    const secret = this.secret;
    if (!secret) return;
    if (admissionLost(this.readError)) {
      this.secret = null;
      return;
    }
    const current = this.read.value;
    if (current?.status !== "ready" || current.data === this.secretAgainst) return;
    if (!current.data.some(({ id }) => id === secret.id)) this.secret = null;
  }

  protected reset() {
    this.adding = false;
    this.closed = false;
    this.revoking = null;
    this.secret = null;
    this.secretAgainst = undefined;
    this.copyFeedback = undefined;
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
      : "Programs such as Home Assistant or a scale reach your spools with a client's id and secret. A client belongs to the workshop. Only Admins can revoke it.";
    return card("api-clients", "Filament API clients", "Workshop", this.body(), intro);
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
    if (this.closed || isClosed(this.readError)) return this.signInFirst();
    const entries = data(this.read.value);
    return html`
      ${this.readNotice(entries)}
      ${this.revoking ? nothing : alert(this.notice)}
      ${clientRows(entries, this.busy, (client) => this.askRevoke(client))}
      ${this.editor(entries)}
      ${entries && this.revoking ? this.confirmRevoke(this.revoking) : nothing}
    `;
  }

  private readNotice(entries: Client[] | undefined) {
    if (!this.readError) return nothing;
    return alert(entries ? "API clients may be out of date. Reload to try again." : unread);
  }

  private editor(entries: Client[] | undefined) {
    if (this.secret) return this.shown(this.secret);
    return entries ? this.registering() : nothing;
  }

  private askRevoke(client: Client) {
    this.revoking = client;
    this.notice = null;
    this.update();
  }

  private waitForPolicy() {
    if (this.context?.policy === "open") return this.signInFirst();
    if (this.context?.policy === "unavailable")
      return alert("Could not check whether sign-in is required. Reload to try again.");
    return status("Checking sign-in settings…");
  }

  private registering() {
    const edit = (adding: boolean) => {
      this.adding = adding;
      this.notice = null;
      this.update();
    };
    return this.adding
      ? registrationForm(
          this.busy,
          (event) => this.register(event),
          () => edit(false),
        )
      : actions(button("Register a client", () => edit(true), { disabled: this.busy }));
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
        this.copyFeedback = undefined;
        this.notice = outcome.at === "lost" ? lostRegistration : (outcome.notice ?? null);
      },
      (error) => this.refused(error),
    ).finally(() => {
      secret = null;
    });
  }

  private refused(error: unknown) {
    if (isClosed(error)) {
      this.reset();
      this.closed = true;
    } else this.notice = error instanceof Refusal ? error.message : unchanged;
  }

  private shown(secret: Registration) {
    const address = this.context?.ingressPath ? null : `${this.context?.returnUrl.origin}/api/filament/v1/token`;
    const report = (message: string, state: CopyFeedback["state"]) => {
      if (this.secret !== secret) return;
      this.copyFeedback = { message, state };
      this.update();
    };
    return shownSecret(secret, address, this.copyFeedback, report, () => {
      this.secret = null;
      this.update();
    });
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

function noRead(status: string | undefined) {
  return status === "signed-out" || status === "not-installed";
}

function isClosed(error: unknown) {
  return error instanceof Refusal && error.status === 403;
}
