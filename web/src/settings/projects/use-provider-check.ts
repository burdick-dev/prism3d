import { useState } from "react";
import { testDiscoverConnection } from "../../projects/data/api";
import { useOneAtATime } from "../../workshop/data/use-one-at-a-time";
import type { useEditor } from "./use-editor";

async function check(id: string) {
  try {
    return await testDiscoverConnection(id);
  } catch {
    return "failed" as const;
  }
}

export function useBuiltInCheck() {
  const { busy, run } = useOneAtATime();
  const [passed, setPassed] = useState<boolean>();
  const [limited, setLimited] = useState(false);
  function test() {
    run(async () => {
      const result = await check("searxng");
      setLimited(result === "rate-limited");
      if (result !== "rate-limited") setPassed(result === "verified");
    });
  }
  return { busy, passed, limited, test };
}

/** The test result is transient feedback. Only Settings knows the latest saved health. */
export function useProviderCheck(id: string, editor: ReturnType<typeof useEditor>, close: () => void) {
  const { busy, run } = useOneAtATime();
  const [result, setResult] = useState<Awaited<ReturnType<typeof check>>>();

  function test() {
    run(async () => {
      setResult(undefined);
      const outcome = await check(id);
      await editor.refreshCheck(outcome === "conflict");
      if (outcome === "conflict") close();
      else setResult(outcome);
    });
  }

  const problem = result === "failed" ? "Could not test the connection. Try again." : null;
  return { busy, result, problem, test, clear: () => setResult(undefined) };
}
