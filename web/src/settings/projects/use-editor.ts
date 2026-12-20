import { useRef, useState } from "react";
import { putDiscoverSettings, type SettingsAction, testDiscoverConnection } from "../../projects/data/api";

type EditorAction = SettingsAction["action"] | "test_provider";
type Result = { kind: "success" | "error" | "reload-error" | "rate-limited"; message: string };
type Feedback = Result & { action: EditorAction };

const savedMessages: Record<SettingsAction["action"], string> = {
  save_provider: "Discover settings saved.",
  remove_provider: "Key removed. Discover search is disabled.",
  add_community: "Community added.",
  remove_community: "Community removed.",
};
const saveFailed = "Could not save Discover settings. Check your entries and try again.";
const providerSaveFailed = "Could not save Discover search. Check the provider and API key and try again.";
const testFailed = "Could not test the connection. Check the provider and API key and try again.";
const testRateLimited = "The search provider reached its request limit. Try again later.";

export function isProviderFormAction(action: EditorAction | undefined) {
  return action === "save_provider" || action === "test_provider";
}

/** Keep one operation in flight, including the reload that follows a write. */
export function useEditor(refresh: () => Promise<{ isError: boolean }>) {
  const running = useRef(false);
  const [operation, setOperation] = useState<EditorAction>();
  const [feedback, setFeedback] = useState<Feedback>();

  function clear() {
    setFeedback(undefined);
  }

  async function run(action: EditorAction, effect: () => Promise<Result>, fallback: string) {
    if (running.current) return;
    running.current = true;
    setOperation(action);
    clear();
    try {
      const result = await effect();
      setFeedback({ ...result, action });
      return result.kind;
    } catch {
      setFeedback({ kind: "error", message: fallback, action });
      return "error";
    } finally {
      running.current = false;
      setOperation(undefined);
    }
  }

  async function save(update: SettingsAction) {
    const fallback = update.action === "save_provider" ? providerSaveFailed : saveFailed;
    const result = await run(
      update.action,
      async () => {
        const outcome = await putDiscoverSettings(update);
        if (update.action === "remove_provider" && outcome === "conflict") {
          const { isError } = await refresh();
          const next = isError ? "Cancel and reload this page." : "Cancel and review the current connection.";
          return { kind: "error", message: `The saved Discover connection changed. ${next}` };
        }
        if (outcome !== "saved") return { kind: "error", message: saveRejection(update.action, outcome) };
        if ((await refresh()).isError) {
          return { kind: "reload-error", message: "Settings were saved, but could not be reloaded." };
        }
        return { kind: "success", message: savedMessages[update.action] };
      },
      fallback,
    );
    return result === "success" || result === "reload-error";
  }

  function test(provider: string) {
    return run(
      "test_provider",
      async () => {
        const outcome = await testDiscoverConnection(provider).catch(() => "failed" as const);
        if (outcome === "rate-limited") return { kind: "rate-limited", message: testRateLimited };
        // A failed provider test can update the saved status too.
        await refresh();
        return outcome === "passed"
          ? { kind: "success", message: "Connection test passed." }
          : { kind: "error", message: testFailed };
      },
      testFailed,
    );
  }

  function reload() {
    void refresh().then(({ isError }) => {
      if (!isError) clear();
    });
  }

  return { busy: Boolean(operation), operation, feedback, clear, reload, save, test };
}

function saveRejection(action: SettingsAction["action"], outcome: "invalid" | "conflict") {
  if (action === "save_provider") return providerSaveFailed;
  if (action !== "add_community") return saveFailed;
  if (outcome === "conflict") return "That domain is already a Discover community, or your list is full.";
  return "Could not add the community. Check the name and domain.";
}
