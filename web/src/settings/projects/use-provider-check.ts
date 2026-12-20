import { useState } from "react";
import { type SearchProviderInfo, testDiscoverConnection } from "../../projects/data/api";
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
  function test() {
    run(async () => setPassed((await check("searxng")) === "verified"));
  }
  return { busy, passed, test };
}

/** Settings owns successful checks. Only the failure for this saved key is local. */
export function useProviderCheck(provider: SearchProviderInfo, editor: ReturnType<typeof useEditor>) {
  const { busy, run } = useOneAtATime();
  const connection = provider.connection_revision ?? provider;
  const [failure, setFailure] = useState<{ connection: typeof connection; at: number }>();

  function test() {
    run(async () => {
      const result = await check(provider.id);
      if (result === "failed") {
        setFailure({ connection, at: Date.now() });
        return;
      }
      await editor.refreshCheck(result);
      setFailure(undefined);
    });
  }

  const failedAt = failure?.connection === connection ? failure.at : undefined;
  return { busy, failedAt, test };
}
