import { useRef, useState } from "react";
import {
  type DiscoverSettings,
  putDiscoverSettings,
  type SettingsUpdate,
  testDiscoverConnection,
} from "../../projects/data/api";

type Feedback = { success?: string; error?: string };

export function customCommunities(settings: DiscoverSettings) {
  return settings.communities.filter(({ custom }) => custom).map(({ domain, name }) => ({ domain, name }));
}

/** Serialize changes: the settings API replaces the community list along with the provider. */
export function useEditor(refresh: () => Promise<{ isError: boolean }>) {
  const running = useRef(false);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<Feedback>();

  async function run(effect: () => Promise<Feedback>, fallback: string) {
    if (running.current) return false;
    running.current = true;
    setBusy(true);
    setFeedback(undefined);
    try {
      setFeedback(await effect());
      return true;
    } catch {
      setFeedback({ error: fallback });
      return false;
    } finally {
      running.current = false;
      setBusy(false);
    }
  }

  function save(update: SettingsUpdate, success: string) {
    return run(async () => {
      await putDiscoverSettings(update);
      return (await refresh()).isError ? { error: "Settings were saved, but could not be reloaded." } : { success };
    }, "Could not save Discover settings. Check your entries and try again.");
  }

  function test(provider: string, key?: string) {
    return run(async () => {
      await testDiscoverConnection(provider, key);
      return { success: "Connection test passed. Testing does not save changes." };
    }, "Could not test the connection. Check the provider and API key and try again.");
  }

  return { busy, feedback, clear: () => setFeedback(undefined), save, test };
}
