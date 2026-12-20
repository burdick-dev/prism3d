import { useState } from "react";
import { testDiscoverConnection } from "../../projects/data/api";
import { useOneAtATime } from "../../workshop/data/use-one-at-a-time";

/** The server remembers successful checks only. Keep the latest attempt with its provider for this visit. */
export function useProviderCheck(id: string) {
  const { busy, run } = useOneAtATime();
  const [result, setResult] = useState<{ passed: boolean; at: number }>();

  function test() {
    run(async () => {
      try {
        await testDiscoverConnection(id);
        setResult({ passed: true, at: Date.now() });
      } catch {
        setResult({ passed: false, at: Date.now() });
      }
    });
  }

  return { busy, result, test, reset: () => setResult(undefined) };
}
