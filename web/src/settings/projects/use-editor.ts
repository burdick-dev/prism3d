import { useRef, useState } from "react";
import { putDiscoverSettings, type SettingsAction } from "../../projects/data/api";

/** `code` names which failure the message stands for; a success has none. */
type Feedback = { kind: "success" | "error" | "provider-error" | "reload-error"; message: string; code?: string };

const savedMessages: Record<SettingsAction["action"], string> = {
  save_provider: "Search provider connected.",
  remove_provider: "Key removed.",
  set_default_provider: "Default search provider saved.",
  add_community: "Community added.",
  remove_community: "Community removed.",
};
const saveFailed = "Could not save Discover settings. Check your entries and try again.";
export const requestLimit = "The search provider reached its request limit. Try again later.";
type Refresh = () => Promise<{ isError: boolean }>;

/** Keep one operation in flight, including the reload that follows a write. */
export function useEditor(refresh: Refresh) {
  const running = useRef(false);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<Feedback>();
  const [action, setAction] = useState<SettingsAction["action"]>();

  function clear() {
    setFeedback(undefined);
    setAction(undefined);
  }

  async function save(update: SettingsAction) {
    if (running.current) return false;
    running.current = true;
    setBusy(true);
    clear();
    setAction(update.action);
    try {
      const result = await saveSettings(update, refresh);
      setFeedback(result);
      return finished(update, result);
    } finally {
      running.current = false;
      setBusy(false);
    }
  }

  function reload() {
    clear();
    void refresh();
  }

  async function refreshCheck(conflict: boolean) {
    clear();
    const { isError } = await refresh();
    if (conflict) setFeedback(connectionChanged(isError));
  }

  return { action, busy, feedback, clear, reload, save, refreshCheck };
}

function finished(update: SettingsAction, result: Feedback) {
  // A conflict belongs outside the dialog: discard any draft or stale confirmation.
  if ("provider" in update) return result.kind !== "provider-error";
  return result.kind === "success" || result.kind === "reload-error";
}

function connectionChanged(reloadFailed: boolean): Feedback {
  const message = "The saved Discover connection changed.";
  if (reloadFailed) {
    return {
      kind: "reload-error",
      code: "connection_changed_unread",
      message: `${message} Reload settings and try again.`,
    };
  }
  return {
    kind: "error",
    code: "connection_changed",
    message: `${message} Review the current settings and try again.`,
  };
}

async function saveSettings(update: SettingsAction, refresh: Refresh): Promise<Feedback> {
  const outcome = await putDiscoverSettings(update).catch(() => "failed" as const);
  if (outcome === "saved") return savedFeedback(update.action, (await refresh()).isError);
  if (outcome === "conflict" && "provider" in update) return connectionChanged((await refresh()).isError);
  return rejectedFeedback(update, outcome);
}

function savedFeedback(action: SettingsAction["action"], reloadFailed: boolean): Feedback {
  if (reloadFailed) {
    return { kind: "reload-error", code: "reload_failed", message: "Settings were saved, but could not be reloaded." };
  }
  return { kind: "success", message: savedMessages[action] };
}

function rejectedFeedback(
  update: SettingsAction,
  outcome: "invalid" | "conflict" | "failed" | "rate-limited",
): Feedback {
  const kind = "provider" in update ? "provider-error" : "error";
  if (outcome === "failed") return { kind, code: "save_failed", message: saveFailed };
  if (outcome === "rate-limited") return { kind, code: "rate_limited", message: requestLimit };
  return { kind, ...saveRejection(update.action, outcome) };
}

function saveRejection(action: SettingsAction["action"], outcome: "invalid" | "conflict") {
  if (action === "save_provider") {
    return { code: "key_unverified", message: "Could not verify this API key. Check the key and try again." };
  }
  if (action === "set_default_provider") {
    const message = "Could not save this default. Choose a provider you can use or No default.";
    return { code: "default_rejected", message };
  }
  if (action !== "add_community") return { code: "save_failed", message: saveFailed };
  if (outcome === "conflict") {
    const message = "That domain is already a Discover community, or your list is full.";
    return { code: "community_conflict", message };
  }
  return { code: "community_invalid", message: "Could not add the community. Check the name and domain." };
}
