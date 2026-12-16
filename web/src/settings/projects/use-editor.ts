import { useRef, useState } from "react";
import { putDiscoverSettings, type SettingsAction, testDiscoverConnection } from "../../projects/data/api";

type Feedback = { kind: "success" | "error" | "reload-error"; message: string };

const savedMessages: Record<SettingsAction["action"], string> = {
  save_provider: "Discover settings saved.",
  remove_provider: "Key removed. Discover search is disabled.",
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

  async function run(effect: () => Promise<Feedback>, fallback: string) {
    if (running.current) return false;
    running.current = true;
    setBusy(true);
    clear();
    try {
      const result = await effect();
      setFeedback(result);
      return result.kind !== "error";
    } catch {
      setFeedback({ kind: "error", message: fallback });
      return false;
    } finally {
      running.current = false;
      setBusy(false);
    }
  }

  function save(update: SettingsAction) {
    return run(async () => {
      const outcome = await putDiscoverSettings(update);
      if (outcome !== "saved") return { kind: "error", message: saveRejection(update.action, outcome) };
      if ((await refresh()).isError) {
        return { kind: "reload-error", message: "Settings were saved, but could not be reloaded." };
      }
      return { kind: "success", message: savedMessages[update.action] };
    }, saveFailed);
  }

  function test(provider: string, key?: string) {
    return run(async () => {
      await testDiscoverConnection(provider, key);
      return { kind: "success", message: "Connection test passed. Testing does not save changes." };
    }, "Could not test the connection. Check the provider and API key and try again.");
  }

  function reload() {
    clear();
    void refresh();
  }

  return { busy, feedback, clear, reload, save, test };
}

function saveRejection(action: SettingsAction["action"], outcome: "invalid" | "conflict") {
  if (action !== "add_community") return saveFailed;
  if (outcome === "conflict") return "That domain is already a Discover community, or your list is full.";
  return "Could not add the community. Check the name and domain.";
}
