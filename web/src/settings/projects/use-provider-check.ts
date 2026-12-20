import { useState } from "react";
import { testDiscoverConnection, testSearxngConnection } from "../../projects/data/api";
import { useOneAtATime } from "../../workshop/data/use-one-at-a-time";
import type { useEditor } from "./use-editor";

async function check(id: string) {
  try {
    return await testDiscoverConnection(id);
  } catch {
    return "failed" as const;
  }
}

export function useBuiltInCheck(selected?: string[]) {
  const { busy, run } = useOneAtATime();
  const selection = JSON.stringify(selected);
  type Result = Awaited<ReturnType<typeof testSearxngConnection>> | "failed";
  const [checked, setChecked] = useState<{ selection: string | undefined; result: Result }>();
  function test() {
    run(async () => {
      const result = await testSearxngConnection().catch(() => "failed" as const);
      setChecked({ selection, result });
    });
  }
  const result = checked?.selection === selection ? checked?.result : undefined;
  return { busy, result, test, clear: () => setChecked(undefined) };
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
