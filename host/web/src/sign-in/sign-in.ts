import { html, LitElement, nothing } from "lit";
import { atAnotherAddress, intro, type Product, problem } from "./card";
import { Ceremony } from "./ceremony";
import { readChoices } from "./choices";
import { elsewhere, joinError, noPasskeys, type SignInChoices, safeNext, shouldSkipSignIn, signInStart } from "./flow";
import { addPasskey, joinWithPasskey, signInWithPasskey } from "./passkey";
import "./sign-in.css";

type Choices = { kind: "loading" } | { kind: "failed" } | { kind: "ready"; data: SignInChoices };

class SignIn extends LitElement {
  static override properties = { product: { type: String } };

  declare product: Product | undefined;
  private next = "/";
  private queryError: string | null = null;
  private choices: Choices = { kind: "loading" };
  private read: AbortController | null = null;
  private readonly signIn = new Ceremony(this);
  private readonly join = new Ceremony(this);
  private readonly add = new Ceremony(this);

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    const params = new URLSearchParams(window.location.search);
    this.next = safeNext(params.get("next"));
    this.queryError = params.get("error");
    this.choices = { kind: "loading" };
    this.requestUpdate();
    this.read = new AbortController();
    void this.load(this.read.signal, params.has("stay"));
  }

  override disconnectedCallback() {
    this.read?.abort();
    super.disconnectedCallback();
  }

  private async load(signal: AbortSignal, stay: boolean) {
    const data = await readChoices(signal);
    if (signal.aborted) return;
    const only = data?.providers[0];
    if (data && only && shouldSkipSignIn(data, this.queryError, stay)) {
      window.location.assign(signInStart(only.id, this.next));
      return;
    }
    this.choices = data ? { kind: "ready", data } : { kind: "failed" };
    this.requestUpdate();
  }

  protected override render() {
    const data = this.choices.kind === "ready" ? this.choices.data : null;
    const there = elsewhere(data?.address, window.location);
    const product = this.product === "filament" ? "filament" : "workshop";
    return html`
      <main class="gate-card">
        ${
          there
            ? atAnotherAddress(product, there)
            : html`
              ${intro(product, data?.setup ?? false, data?.passkeys ?? true, this.next)}
              ${problem(this.queryError)}
              ${
                this.choices.kind === "failed"
                  ? html`<p class="banner" role="alert" data-error="choices-unavailable">The ways to sign in could not be read.</p>`
                  : nothing
              }
              ${data ? this.renderChoices(data) : nothing}
            `
        }
      </main>
    `;
  }

  private renderChoices(choices: SignInChoices) {
    const { passkeys, providers, setup } = choices;
    const why = passkeys ? nothing : html`<p class="no-passkeys">${noPasskeys}</p>`;
    if (!passkeys && providers.length === 0) return why;
    // While setup is due, anyone signing in without a code would only be refused.
    if (setup) return html`${why}${this.joinForm(choices)}`;
    return html`
      ${why}
      <div class="continues">
        ${
          passkeys
            ? html`
              ${problem(this.signIn.error)}
              <button type="button" class="continue primary" ?disabled=${this.signIn.busy} @click=${this.startPasskey}>
                Sign in with a passkey
              </button>
            `
            : nothing
        }
        ${providers.map(
          ({ id, name }) => html`<a class="continue" href=${signInStart(id, this.next)}>Continue with ${name}</a>`,
        )}
      </div>
      <details class="join" ?open=${joinError(this.queryError)}>
        <summary>Have an invite code?</summary>
        ${this.joinForm(choices)}
      </details>
      ${passkeys ? html`<details class="join"><summary>Adding a device?</summary>${this.addForm()}</details>` : nothing}
    `;
  }

  private startPasskey() {
    void this.signIn.run(this.next, (signal) => signInWithPasskey(undefined, signal));
  }

  private joinForm({ setup, passkeys, providers }: SignInChoices) {
    const verb = setup ? "Set up" : "Join";
    return html`
      <form class="join-form" method="post" action="/login/join" @submit=${this.submitJoin}>
        ${problem(this.join.error)}
        <input type="hidden" name="next" .value=${this.next} />
        ${codeInput(setup ? "Setup code" : "Invite code")}
        <label>Your name <input name="name" required maxlength="60" autocomplete="nickname" /></label>
        <div class="continues">
          ${
            passkeys
              ? html`<button type="submit" class="continue primary" data-passkey ?disabled=${this.join.busy}>${verb} with a passkey</button>`
              : nothing
          }
          ${providers.map(
            ({ id, name }) =>
              html`<button type="submit" class="continue" name="provider" value=${id}>${verb} with ${name}</button>`,
          )}
        </div>
      </form>
    `;
  }

  private submitJoin(event: SubmitEvent) {
    const { currentTarget, submitter } = event;
    if (!(currentTarget instanceof HTMLFormElement) || !submitter?.hasAttribute("data-passkey")) return;
    event.preventDefault();
    const form = new FormData(currentTarget);
    const code = String(form.get("code") ?? "");
    const name = String(form.get("name") ?? "");
    void this.join.run(this.next, (signal) => joinWithPasskey(code, name, undefined, signal));
  }

  private addForm() {
    return html`
      <form class="join-form" @submit=${this.submitAdd}>
        ${problem(this.add.error)}
        <p>
          Enter your Add a device code or your saved personal recovery code. Recovery replaces your old passkeys and signs
          out your other sessions.
        </p>
        ${codeInput("Device or recovery code")}
        <div class="continues">
          <button type="submit" class="continue primary" ?disabled=${this.add.busy}>Add a passkey</button>
        </div>
      </form>
    `;
  }

  private submitAdd(event: SubmitEvent) {
    event.preventDefault();
    if (!(event.currentTarget instanceof HTMLFormElement)) return;
    const code = String(new FormData(event.currentTarget).get("code") ?? "");
    void this.add.run(this.next, (signal) => addPasskey(code, undefined, signal));
  }
}

function codeInput(label: "Setup code" | "Invite code" | "Device or recovery code") {
  return html`<label>${label} <input name="code" required autocomplete="off" spellcheck="false" placeholder="XXXX-XXXX-XXXX" /></label>`;
}

/** Only local sign-in documents place this tag, outside the authenticated frame. */
export function defineSignIn() {
  if (!customElements.get("prism3d-sign-in")) customElements.define("prism3d-sign-in", SignIn);
}
