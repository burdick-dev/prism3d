import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import { banner, button } from "../ui";
import {
  accessDenied,
  reloadStorage,
  type StorageLocation,
  type StorageSettings,
  type StorageUpdate,
  saveStorage,
} from "./data";
import { type BucketDraft, emptyBucket } from "./draft";

export type StorageDraft =
  | {
      readonly target: "add";
      readonly settings: StorageSettings;
      bucket: BucketDraft;
      filesystem: boolean;
      root: string;
    }
  | {
      readonly target: "manage";
      readonly settings: StorageSettings;
      readonly location: StorageLocation;
      bucket: BucketDraft;
      name: string;
      removing: boolean;
    };

type Feedback =
  | { kind: "saved"; action: StorageUpdate["action"] }
  | { kind: "failed" | "conflict"; code: string; message: string };

async function settle(result: Promise<Feedback | undefined>, failure: Feedback) {
  try {
    return { denied: false, feedback: await result };
  } catch (error) {
    return { denied: error instanceof Error && accessDenied(error), feedback: failure };
  }
}

const conflict: Feedback = {
  kind: "conflict",
  code: "conflict",
  message:
    "Storage settings changed or the location is in use. Reload to discard edits and review the latest settings.",
};

const invalidMessages: Record<StorageUpdate["action"], string> = {
  add_s3: "Could not test and save the bucket. Check the name, destination and credentials.",
  add_filesystem: "Could not test and save the server folder. Check the name and folder access.",
  rotate: "Could not test and save the bucket credentials. Check both keys and try again.",
  rename: "Could not rename this location. Check the name and try again.",
  make_default: "This location is unavailable. Check its connection before making it the default.",
  remove: "Could not remove this location. Check that it is not the default or in use.",
};

export class StorageEditor {
  draft: StorageDraft | undefined;
  denied = false;
  private feedback: Feedback | undefined;
  private operation: symbol | undefined;
  private runtime: BrowserRuntime | undefined;
  private session: BrowserRuntime["session"] | undefined;
  private removed = false;

  constructor(private readonly host: LitElement) {}

  get busy() {
    return !!this.operation;
  }

  get disabled() {
    return this.busy || this.feedback?.kind === "conflict" || this.denied;
  }

  use(runtime: BrowserRuntime | undefined) {
    if (this.runtime === runtime && this.session === runtime?.session) return false;
    this.runtime = runtime;
    this.session = runtime?.session;
    this.reset();
    return true;
  }

  reset() {
    this.operation = undefined;
    this.draft = undefined;
    this.feedback = undefined;
    this.denied = false;
    this.removed = false;
  }

  open(settings: StorageSettings, location?: StorageLocation) {
    if (this.disabled) return;
    const bucket = { name: "", ...emptyBucket };
    const root = settings.roots[0] ?? "";
    // The edits belong to the revision shown at open, not any later background refresh.
    this.draft = location
      ? { target: "manage", settings, location, bucket, name: location.name, removing: false }
      : { target: "add", settings, bucket, root, filesystem: !!root };
    this.change();
  }

  cancel = () => {
    if (this.busy) return;
    this.draft = undefined;
    this.change();
  };

  change() {
    if (this.feedback?.kind !== "conflict") this.feedback = undefined;
    this.host.requestUpdate();
  }

  submit(update: StorageUpdate, revision: string) {
    if (this.disabled) return;
    this.run(
      async (runtime) => {
        const outcome = await saveStorage(runtime, update, revision);
        if (outcome.status === "conflict") return conflict;
        if (outcome.status === "invalid") {
          return { kind: "failed", code: `${update.action}_invalid`, message: invalidMessages[update.action] };
        }
        return { kind: "saved", action: update.action };
      },
      { kind: "failed", code: "save_failed", message: "Could not save storage settings. Try again." },
    );
  }

  renderFeedback() {
    if (this.busy) return html`<p role="status">Updating storage settings…</p>`;
    const feedback = this.feedback;
    if (!feedback) return nothing;
    if (feedback.kind === "saved") return html`<p role="status">Storage settings saved.</p>`;
    return html`
      ${banner(feedback.code, feedback.message)}
      ${
        feedback.kind === "conflict"
          ? button("Reload storage settings", this.reload, { variant: "secondary" })
          : nothing
      }
    `;
  }

  private reload = () => {
    this.run(
      async (runtime) => {
        await reloadStorage(runtime);
        return undefined;
      },
      { kind: "conflict", code: "reload_failed", message: "Could not reload storage settings. Try again." },
    );
  };

  takeRemovalFocus() {
    const removed = this.removed;
    this.removed = false;
    return removed;
  }

  private run(task: (runtime: BrowserRuntime) => Promise<Feedback | undefined>, failure: Feedback) {
    const runtime = this.runtime;
    if (!runtime?.session || this.session !== runtime.session || this.busy || !this.host.isConnected) return;
    const operation = Symbol();
    this.operation = operation;
    this.host.requestUpdate();
    void this.finish(task(runtime), failure, operation);
  }

  private async finish(result: Promise<Feedback | undefined>, failure: Feedback, operation: symbol) {
    const { denied, feedback } = await settle(result, failure);
    if (this.operation !== operation || this.session !== this.runtime?.session) return;
    this.operation = undefined;
    this.applyResult(denied, feedback);
    this.host.requestUpdate();
  }

  private applyResult(denied: boolean, feedback: Feedback | undefined) {
    this.denied = denied || (this.denied && !!feedback);
    this.feedback = feedback;
    this.removed = feedback?.kind === "saved" && feedback.action === "remove";
    if (denied || !feedback || feedback.kind === "saved") this.draft = undefined;
  }

  retryAccess = () => this.reload();
}
