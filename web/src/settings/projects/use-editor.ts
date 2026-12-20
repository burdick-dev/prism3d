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

/** Keep one operation in flight, including the reload that follows a write. */
export function useEditor(refresh: () => Promise<{ isError: boolean }>) {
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
    const kind = "provider" in update ? "provider-error" : "error";
    try {
      const outcome = await putDiscoverSettings(update);
      if (outcome !== "saved") {
        setFeedback({ kind, message: saveRejection(update.action, outcome) });
        return false;
      }
      if ((await refresh()).isError) {
        setFeedback({ kind: "reload-error", message: "Settings were saved, but could not be reloaded." });
      } else {
        setFeedback({ kind: "success", message: savedMessages[update.action] });
      }
      return true;
    } catch {
      setFeedback({ kind, message: saveFailed });
      return false;
    } finally {
      running.current = false;
      setBusy(false);
    }
  }

  function reload() {
    clear();
    void refresh();
  }

  return { busy, feedback, clear, reload, save };
}

function saveRejection(action: SettingsAction["action"], outcome: "invalid" | "conflict") {
  if (action === "save_provider") return "Could not verify this API key. Check the key and try again.";
  if (action !== "add_community") return saveFailed;
  if (outcome === "conflict") return "That domain is already a Discover community, or your list is full.";
  return "Could not add the community. Check the name and domain.";
}
