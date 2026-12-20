import { useRef, useState } from "react";
import { putDiscoverSettings, type SettingsAction } from "../../projects/data/api";

type Feedback = { kind: "success" | "error" | "provider-error" | "reload-error"; message: string };

const savedMessages: Record<SettingsAction["action"], string> = {
  save_provider: "Search provider connected.",
  remove_provider: "Key removed.",
  add_community: "Community added.",
  remove_community: "Community removed.",
};
const saveFailed = "Could not save Discover settings. Check your entries and try again.";
type Refresh = () => Promise<{ isError: boolean }>;

/** Keep one operation in flight, including the reload that follows a write. */
export function useEditor(refresh: Refresh) {
  const running = useRef(false);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<Feedback>();

  function clear() {
    setFeedback(undefined);
  }

  async function save(update: SettingsAction) {
    if (running.current) return false;
    running.current = true;
    setBusy(true);
    clear();
    try {
      const result = await saveSettings(update, refresh);
      setFeedback(result);
      return result.kind === "success" || result.kind === "reload-error";
    } finally {
      running.current = false;
      setBusy(false);
    }
  }

  function reload() {
    clear();
    void refresh();
  }

  async function refreshCheck(result: "verified" | "conflict") {
    clear();
    await refresh();
    if (result === "conflict") {
      setFeedback({
        kind: "error",
        message: "The saved connection changed during the test. Review the current settings.",
      });
    }
  }

  return { busy, feedback, clear, reload, save, refreshCheck };
}

async function saveSettings(update: SettingsAction, refresh: Refresh): Promise<Feedback> {
  const kind = "provider" in update ? "provider-error" : "error";
  try {
    const outcome = await putDiscoverSettings(update);
    if (outcome !== "saved") return { kind, message: saveRejection(update.action, outcome) };
    return savedFeedback(update.action, (await refresh()).isError);
  } catch {
    return { kind, message: saveFailed };
  }
}

function savedFeedback(action: SettingsAction["action"], reloadFailed: boolean): Feedback {
  if (reloadFailed) return { kind: "reload-error", message: "Settings were saved, but could not be reloaded." };
  return { kind: "success", message: savedMessages[action] };
}

function saveRejection(action: SettingsAction["action"], outcome: "invalid" | "conflict") {
  if (action === "save_provider") return "Could not verify this API key. Check the key and try again.";
  if (action !== "add_community") return saveFailed;
  if (outcome === "conflict") return "That domain is already a Discover community, or your list is full.";
  return "Could not add the community. Check the name and domain.";
}
