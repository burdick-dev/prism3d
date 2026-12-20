import { useEffect, useState } from "react";
import type { Result } from "./api";

export type Resource<T> = { result: Result<T> | null; retry: () => void };

export function useResource<T>(read: (signal: AbortSignal) => Promise<Result<T>>, enabled = true) {
  const [result, setResult] = useState<Result<T> | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    if (!enabled) return;
    const controller = new AbortController();
    void read(controller.signal).then((next) => {
      if (!controller.signal.aborted) setResult(next);
    });
    return () => controller.abort();
  }, [read, attempt, enabled]);

  return {
    result,
    update(change: (current: T) => T) {
      setResult((previous) => (previous?.ok ? { ok: true, data: change(previous.data) } : previous));
    },
    retry() {
      setResult(null);
      setAttempt((value) => value + 1);
    },
  };
}
