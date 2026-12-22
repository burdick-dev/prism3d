import { useLayoutEffect, useRef, useState } from "react";
import { duration } from "./card-text";
import { type PrusaFleet, type PrusaPrinter, postPrusaPrinter } from "./use-prusa-fleet";

export type PrusaPhoto = { url: string; capturedAt: string; age: number; receivedAt: number };
type View =
  | { state: "closed" | "loading" }
  | { state: "ready"; photo: PrusaPhoto }
  | { state: "failed"; error: SnapshotRefusal };
const closed = { state: "closed" } as const;
const unavailable = { state: "failed", error: "unavailable" } as const;

/** What a refused snapshot says, by the reason it was refused. */
export const snapshotRefusals = {
  access: "You no longer have access to this snapshot.",
  busy: "The Prusa connection changed or is busy. Try again shortly.",
  throttled: "Too many requests. Wait before trying again.",
  unavailable: "Snapshot unavailable. Try again later.",
};
type SnapshotRefusal = keyof typeof snapshotRefusals;

function refusal(status: number): SnapshotRefusal {
  if (status === 401 || status === 403) return "access";
  if (status === 409) return "busy";
  if (status === 429) return "throttled";
  return "unavailable";
}

function captureDetails(headers: Headers) {
  const capturedAt = headers.get("X-Prusa-Captured-At");
  const seconds = headers.get("X-Prusa-Age-Seconds");
  const age = Number(seconds);
  if (!capturedAt || !Number.isFinite(Date.parse(capturedAt))) return;
  if (!seconds || !/^\d+$/.test(seconds) || !Number.isSafeInteger(age)) return;
  return { capturedAt, age, receivedAt: Date.now() };
}

async function readPhoto(response: Response, signal: AbortSignal): Promise<View> {
  if (response.status !== 200) return { state: "failed", error: refusal(response.status) };
  const capture = captureDetails(response.headers);
  if (!capture) return unavailable;
  const blob = await response.blob();
  signal.throwIfAborted();
  if (blob.type !== "image/jpeg" || !blob.size) return unavailable;
  const url = URL.createObjectURL(blob);
  signal.addEventListener("abort", () => URL.revokeObjectURL(url), { once: true });
  return { state: "ready", photo: { url, ...capture } };
}

/** One click owns a request and its object URL. No query, media cache or scheduled retry. */
export function usePrusaSnapshot(source: PrusaPrinter, fleet: PrusaFleet) {
  const [view, setView] = useState<View>(closed);
  const active = useRef<AbortController | null>(null);
  useLayoutEffect(() => {
    // The access boundary can hide and resume this tree with React Activity.
    setView(closed);
    return () => active.current?.abort();
  }, []);

  function discard(next: View) {
    active.current?.abort();
    setView(next);
  }

  async function request() {
    discard({ state: "loading" });
    const controller = new AbortController();
    active.current = controller;
    const { signal } = controller;
    try {
      const response = await postPrusaPrinter(source, "snapshot", signal);
      const result = await readPhoto(response, signal);
      if (signal.aborted) return;
      setView(result);
      // A conflict can also mean a busy account. Recheck local access, never retry the photo.
      if ([401, 403, 409].includes(response.status)) void fleet.reload();
    } catch {
      if (!signal.aborted) discard(unavailable);
    }
  }

  return { view, request, close: () => discard(closed), failed: () => discard(unavailable) };
}

/** Use the server's age, not the difference between the camera's clock and this browser's. */
export function captureAge({ age, receivedAt }: PrusaPhoto, now: number) {
  const seconds = age + Math.max(0, Math.floor((now - receivedAt) / 1000));
  const minutes = Math.floor(seconds / 60);
  const text = minutes < 1 ? `${seconds}s` : minutes < 60 ? `${minutes}m` : duration(minutes * 60);
  return { text, stale: minutes >= 5 };
}
