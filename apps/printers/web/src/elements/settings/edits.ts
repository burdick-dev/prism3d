import type { BrowserRuntime, Mutation, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { ReadbackFailed, SettingUnavailable } from "../../settings/preferences";
import { banner } from "../../settings/view";

type Key = "fleet" | "camera" | "policy";
type Feedback = { code: string; text: string };
type Edit = { pending?: boolean; verify?: boolean; feedback?: Feedback };

export function profileChanged(name: string): Feedback {
  return { code: "profile_changed", text: `Your signed-in profile changed. Review the ${name} and try again.` };
}

export function signedOut(error: unknown) {
  return error instanceof SettingUnavailable && error.status === 401;
}

type Owner = {
  runtime(): BrowserRuntime;
  refresh(): void;
  connected(): boolean;
  signIn(): void;
  closeFleet(): void;
};

/** Tracks the local state of one editor per resource, not another copy of its saved value. */
export class PreferenceEdits {
  private byKey: Record<Key, Edit> = { fleet: {}, camera: {}, policy: {} };

  constructor(private readonly owner: Owner) {}

  reset() {
    this.byKey = { fleet: {}, camera: {}, policy: {} };
  }

  state(key: Key) {
    return this.byKey[key];
  }

  clear(key: Key) {
    this.set(key, {});
  }

  private set(key: Key, edit: Edit) {
    this.byKey[key] = edit;
    this.owner.refresh();
  }

  private current(edits: typeof this.byKey) {
    return this.byKey === edits && this.owner.connected();
  }

  async save<Input, Output>(
    key: Key,
    mutation: Mutation<Input, Output>,
    input: Input,
    complete: (result: Output) => Feedback | undefined,
    failed: string,
  ) {
    if (this.byKey[key].pending || this.byKey[key].verify) return;
    const edits = this.byKey;
    this.set(key, { pending: true });
    try {
      const result = await this.owner.runtime().mutate(mutation, input);
      if (this.current(edits)) this.saved(key, complete(result));
    } catch (error) {
      if (this.current(edits)) this.saveFailed(key, error, failed);
    }
  }

  private saved(key: Key, feedback: Feedback | undefined) {
    this.set(key, feedback ? { feedback } : {});
  }

  private saveFailed(key: Key, error: unknown, message: string) {
    if (signedOut(error) && key === "policy") this.owner.signIn();
    if (error instanceof ReadbackFailed || error instanceof SettingUnavailable) {
      if (key === "fleet") this.owner.closeFleet();
      this.set(key, { verify: true });
    } else {
      this.set(key, { feedback: { code: "save_failed", text: message } });
    }
  }

  readError(key: Key, controller: Pick<ResourceController<unknown>, "retry">, message: string) {
    return html`${banner(message, "read_failed")}
      <button type="button" class="secondary" @click=${() => {
        this.clear(key);
        controller.retry();
      }}>Try again</button>`;
  }

  feedback(key: Key) {
    const feedback = this.byKey[key].feedback;
    return feedback ? banner(feedback.text, feedback.code) : nothing;
  }
}
