import { useEffect, useRef, useState } from "react";
import type { CameraConfig } from "../data/camera";
import { type CameraCheck, type CameraResult, checkCamera } from "../data/camera-check";

export type CameraTarget =
  | Exclude<CameraCheck, { source: "url" }>
  | { source: "url"; camera_kind: CameraConfig["kind"] };

/** Read only the requested address on click. Never store a URL in state or use it as a key. */
function request(target: CameraTarget, form: HTMLFormElement | null, snapshot: boolean): CameraCheck {
  if (target.source !== "url") return target;
  const field = form?.elements.namedItem(snapshot ? "snapshot_url" : "camera");
  return { ...target, camera: field instanceof HTMLInputElement ? field.value.trim() : "" };
}

/** The caller keys the control to its input revision so a change also cancels an unfinished test. */
export function CameraTest({ target, snapshot = false }: { target: CameraTarget; snapshot?: boolean }) {
  const pending = useRef<AbortController | null>(null);
  // Nothing yet is `undefined`; a test under way is `null`.
  const [result, setResult] = useState<CameraResult | null>();
  const testing = result === null;
  useEffect(() => () => pending.current?.abort(), []);

  async function test(form: HTMLFormElement | null) {
    if (pending.current) return;
    const controller = new AbortController();
    pending.current = controller;
    setResult(null);
    const ended = await checkCamera(request(target, form, snapshot), controller.signal);
    if (controller.signal.aborted) return;
    pending.current = null;
    setResult(ended);
  }

  return (
    <div>
      <button type="button" className="link" disabled={testing} onClick={(e) => void test(e.currentTarget.form)}>
        {snapshot ? "Test snapshot" : "Test camera"}
      </button>
      {target.source === "builtin" && (
        <p className="hint">
          Tests the built-in camera using the saved printer connection, not unsaved printer details.
        </p>
      )}
      <div role="status" className="hint" data-outcome={result?.code}>
        {testing ? (snapshot ? "Testing snapshot…" : "Testing camera…") : result?.message}
      </div>
    </div>
  );
}
