import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { DiscoverError, type ProviderTest, type SettingsAction, testProvider, updateDiscover } from "./api";

export type Feedback = { kind: "success" | "error" | "provider-error" | "reload-error"; message: string; code: string };

const savedMessages: Record<SettingsAction["action"], string> = {
  save_provider: "Search provider connected.",
  remove_provider: "Key removed.",
  set_default_provider: "Default search provider saved.",
  add_community: "Community added.",
  remove_community: "Community removed.",
};
const saveFailed = "Could not save Discover settings. Check your entries and try again.";
export const requestLimit = "The search provider reached its request limit. Try again later.";

export class DiscoverEditor {
  action: SettingsAction["action"] | undefined;
  feedback: Feedback | undefined;
  busy = false;
  private generation = 0;
  private runtime: BrowserRuntime | undefined;

  constructor(
    private readonly update: () => void,
    private readonly signIn: () => void,
  ) {}

  reset(runtime?: BrowserRuntime) {
    this.generation++;
    this.runtime = runtime;
    this.busy = false;
    this.clear();
  }

  clear() {
    this.feedback = undefined;
    this.action = undefined;
    this.update();
  }

  async save(change: SettingsAction) {
    const runtime = this.runtime;
    if (!runtime || this.busy) return false;
    const generation = this.generation;
    this.clear();
    this.busy = true;
    this.action = change.action;
    try {
      const outcome = await updateDiscover(runtime, change);
      if (generation !== this.generation) return false;
      this.feedback = saveFeedback(change, outcome);
      // A conflict belongs outside the dialog: discard the draft and stale confirmation.
      if ("provider" in change) return this.feedback.kind !== "provider-error";
      return outcome.status === "saved";
    } catch (error) {
      if (generation !== this.generation) return false;
      this.requireSignIn(error);
      this.feedback = rejectedFeedback(change, "failed");
      return false;
    } finally {
      if (generation === this.generation) {
        this.busy = false;
        this.update();
      }
    }
  }

  async check(id: string): Promise<ProviderTest | undefined> {
    const runtime = this.runtime;
    if (!runtime) return;
    const generation = this.generation;
    this.clear();
    try {
      const outcome = await runtime.mutate(testProvider, id);
      if (generation !== this.generation) return;
      if (outcome.status === "conflict") this.feedback = connectionChanged(outcome.latest?.state !== "fresh");
      else if (outcome.latest?.state === "unread") {
        this.feedback = {
          kind: "reload-error",
          code: "check_unread",
          message: "Could not reload the saved connection after testing it.",
        };
      }
      return outcome;
    } catch (error) {
      if (generation !== this.generation) return;
      this.requireSignIn(error);
      return { status: "failed" };
    } finally {
      if (generation === this.generation) this.update();
    }
  }

  requireSignIn(error: unknown) {
    if (error instanceof DiscoverError && error.status === 401) this.signIn();
  }
}

function saveFeedback(change: SettingsAction, outcome: Awaited<ReturnType<typeof updateDiscover>>): Feedback {
  if (outcome.status === "saved") {
    if (outcome.latest.state === "unread") {
      return {
        kind: "reload-error",
        code: "reload_failed",
        message: "Settings were saved, but could not be reloaded.",
      };
    }
    return { kind: "success", message: savedMessages[change.action], code: change.action };
  }
  if (outcome.status === "conflict" && "provider" in change)
    return connectionChanged(outcome.latest?.state !== "fresh");
  return rejectedFeedback(change, outcome.status);
}

function connectionChanged(unread: boolean): Feedback {
  return unread
    ? {
        kind: "reload-error",
        code: "connection_changed_unread",
        message: "The saved Discover connection changed. Reload settings and try again.",
      }
    : {
        kind: "error",
        code: "connection_changed",
        message: "The saved Discover connection changed. Review the current settings and try again.",
      };
}

function rejectedFeedback(
  change: SettingsAction,
  outcome: "invalid" | "conflict" | "failed" | "rate-limited",
): Feedback {
  const kind = "provider" in change ? "provider-error" : "error";
  if (outcome === "failed") return { kind, code: "save_failed", message: saveFailed };
  if (outcome === "rate-limited") return { kind, code: "rate_limited", message: requestLimit };
  return { kind, ...saveRejection(change.action, outcome) };
}

function saveRejection(action: SettingsAction["action"], outcome: "invalid" | "conflict") {
  if (action === "save_provider") {
    return { code: "key_unverified", message: "Could not verify this API key. Check the key and try again." };
  }
  if (action === "set_default_provider") {
    return {
      code: "default_rejected",
      message: "Could not save this default. Choose a provider you can use or No default.",
    };
  }
  if (action !== "add_community") return { code: "save_failed", message: saveFailed };
  if (outcome === "conflict") {
    return {
      code: "community_conflict",
      message: "That domain is already a Discover community, or your list is full.",
    };
  }
  return { code: "community_invalid", message: "Could not add the community. Check the name and domain." };
}
