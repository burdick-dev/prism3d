import { type BrowserRuntime, ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";
import { newId } from "../../screen/id";
import { LibraryReadError } from "../../screen/library";
import { type ReturnPoint, restoreReturnFocus, UPLOADS, uploadId } from "../../screen/navigation";
import {
  type Attempt,
  type Change,
  type ChangeFailure,
  changeUpload,
  newAttempt,
  type PrintUploads,
  sendUpload,
  unconfirmedChange,
  uploadsResource,
} from "./api";
import { failure, missing, type Send, uploadRows } from "./list";
import { confirmation, uploadBanner, uploadDetails } from "./views";
import "./print-uploads.css";

class ProjectsPrintUploads extends LitElement {
  static override properties = {
    runtime: { attribute: false },
    path: { type: String },
    arrived: { type: Boolean },
    point: { attribute: false },
  };
  declare runtime: BrowserRuntime | undefined;
  declare path: string | undefined;
  declare arrived: boolean;
  declare point: ReturnPoint | undefined;

  readonly #list = new ResourceController<PrintUploads>(this);
  readonly #visit = newId();
  #runtime: BrowserRuntime | undefined;
  #session: Session | null | undefined;
  #answer: PrintUploads | undefined;
  #check = 0;
  #hidden = false;
  #scope: string | undefined;
  #send: Send | undefined;
  #asking = false;
  #working = false;
  #error: ChangeFailure | undefined;
  #recovered = false;
  #focus = false;
  #restore = false;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    const view = this.ownerDocument.defaultView;
    this.#hidden = this.ownerDocument.hidden;
    this.ownerDocument.addEventListener("visibilitychange", this.#verify);
    view?.addEventListener("focus", this.#verify);
    view?.addEventListener("pagehide", this.#conceal);
    view?.addEventListener("pageshow", this.#restorePage);
  }

  override disconnectedCallback() {
    const view = this.ownerDocument.defaultView;
    this.ownerDocument.removeEventListener("visibilitychange", this.#verify);
    view?.removeEventListener("focus", this.#verify);
    view?.removeEventListener("pagehide", this.#conceal);
    view?.removeEventListener("pageshow", this.#restorePage);
    super.disconnectedCallback();
  }

  protected override willUpdate(changed: PropertyValues) {
    const runtime = this.runtime ?? runtimeFor(this.ownerDocument);
    if (this.#runtime !== runtime) this.#bind(runtime);
    if (this.#session !== runtime.session) {
      this.#session = runtime.session;
      this.#answer = undefined;
      this.#send = undefined;
      this.#scope = undefined;
    }
    if (changed.has("path") || changed.has("arrived")) {
      this.#asking = false;
      this.#error = undefined;
      this.#recovered = false;
      this.#restore = Boolean(this.point);
      this.#focus = this.arrived && !this.point;
    }
    this.#accept();
  }

  #accept() {
    const value = this.#list.value;
    if (value?.status !== "ready") return;
    const { scope } = value.data;
    if (this.#send && this.#send.attempt.scope !== scope) this.#send = undefined;
    if (this.#scope !== scope) {
      this.dispatchEvent(new CustomEvent("projects-scope", { detail: scope, bubbles: true }));
      this.#scope = scope;
    }
    this.#answer = value.data;
  }

  protected override updated() {
    if (this.#hidden || this.#list.value?.status !== "ready") return;
    if (this.#restore) {
      this.#restore = false;
      restoreReturnFocus(this, this.point);
    } else if (this.#focus) {
      this.#focus = false;
      this.querySelector<HTMLElement>(".projects-print-uploads-title")?.focus();
    }
  }

  #bind(runtime: BrowserRuntime) {
    this.#runtime = runtime;
    this.#list.use(runtime, uploadsResource(this.#visit, this.#check));
  }

  #recheck() {
    if (!this.#runtime || !this.isConnected) return;
    this.#check += 1;
    this.#bind(this.#runtime);
    this.requestUpdate();
  }

  #conceal = () => {
    this.#hidden = true;
    this.requestUpdate();
  };

  #verify = () => {
    if (this.ownerDocument.hidden) this.#conceal();
    else {
      this.#hidden = false;
      this.#recheck();
    }
  };

  #restorePage = (event: PageTransitionEvent) => {
    if (event.persisted) this.#verify();
  };

  #ask = (open: boolean) => {
    this.#asking = open;
    this.#focus = true;
    this.requestUpdate();
  };

  async #sendFile(attempt: Attempt) {
    const runtime = this.#runtime;
    if (!runtime || this.#send?.pending) return;
    const sending = { attempt, pending: true };
    this.#send = sending;
    this.requestUpdate();
    const result = await runtime.mutate(sendUpload, attempt).catch((error: Error) => ({ error }));
    if (this.#send !== sending || this.#session !== runtime.session) return;
    this.#send = { attempt, pending: false, ...result };
    this.#recheck();
  }

  async #change(id: string, change: Change) {
    const runtime = this.#runtime;
    if (!runtime || this.#working) return;
    this.#working = true;
    this.#error = undefined;
    const scope = this.#scope;
    this.requestUpdate();
    const result = await runtime
      .mutate(changeUpload, { id, change })
      .catch((error: Error) => ({ error: unconfirmedChange(error.message) }));
    this.#working = false;
    if (this.#session === runtime.session && this.#scope === scope) {
      this.#finishChange(id, change, result.error);
    }
    this.#recheck();
  }

  #finishChange(id: string, change: Change, error?: ChangeFailure) {
    if (id !== uploadId(this.path ?? "")) return;
    if (this.#asking) this.#ask(false);
    this.#error = error;
    this.#recovered = !error && "discarded" in change && !change.discarded;
  }

  #pick = (event: Event) => {
    if (!(event.target instanceof HTMLInputElement)) return;
    const file = event.target.files?.[0];
    const scope = this.#scope;
    if (file && scope !== undefined) void this.#sendFile(newAttempt(file, scope));
    event.target.value = "";
  };

  protected override render() {
    const view = this.#list.value;
    if (view?.status === "not-installed") return uploadBanner("Projects is not installed.");
    if (view?.status === "signed-out") return failure(true, this.#retry, this.path);
    if (view?.status === "failed")
      return failure(view.error instanceof LibraryReadError && view.error.status === 401, this.#retry, this.path);
    return html`<div class="uploads-content" ?hidden=${this.#hidden || view?.status !== "ready"}>
      ${this.#answer ? this.#screen(this.#answer) : nothing}
    </div>${view?.status === "ready" ? nothing : html`<p role="status">Loading print uploads…</p>`}`;
  }

  #retry = () => this.#list.retry();

  #screen({ uploads }: PrintUploads) {
    const path = this.path ?? UPLOADS;
    if (path === UPLOADS)
      return uploadRows(uploads, this.#send, {
        select: this.#pick,
        choose: () => this.querySelector<HTMLInputElement>("input[type=file]")?.click(),
        retry: () => {
          if (this.#send) void this.#sendFile(this.#send.attempt);
        },
      });
    const upload = uploads.find(({ id }) => id === uploadId(path));
    if (!upload) return missing();
    const actions = {
      busy: this.#working,
      change: (change: Change) => void this.#change(upload.id, change),
      ask: this.#ask,
    };
    return this.#asking && upload.state === "unused"
      ? confirmation(upload, actions)
      : uploadDetails(upload, actions, this.#error, this.#recovered);
  }
}

export { ProjectsPrintUploads as element };
