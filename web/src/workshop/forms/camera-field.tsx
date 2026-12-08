import { useState } from "react";
import { Field } from "../../ui";
import type { Camera } from "../data/printers";

/**
 * The printer's camera address (Figma frame 25). Left empty, a saved camera is kept; the saved
 * address shows without its password, which stays on the server.
 */
export function CameraField({ saved }: { saved: Camera | null | undefined }) {
  const [forget, setForget] = useState(false);
  const kept = saved && !forget ? saved : null;
  return (
    <>
      <Field
        label="Camera URL (optional)"
        name="camera"
        inputMode="url"
        spellCheck={false}
        autoComplete="off"
        placeholder={kept ? kept.shown : "rtsp://camera.local/live"}
        hint={
          kept
            ? "A camera is saved. Leave this empty to keep it, or enter a new address."
            : "RTSP or MJPEG. A username and password in the URL stay on the server."
        }
      />
      {saved ? <ForgetCamera forget={forget} onChange={setForget} /> : null}
    </>
  );
}

/** Marks the saved camera to be forgotten on save, and takes that back. */
function ForgetCamera({ forget, onChange }: { forget: boolean; onChange: (forget: boolean) => void }) {
  if (!forget) {
    return (
      <button type="button" className="link danger" onClick={() => onChange(true)}>
        Forget the saved camera
      </button>
    );
  }
  return (
    <p className="forget">
      <input type="hidden" name="forget_camera" value="1" />
      The saved camera will be forgotten when you save.{" "}
      <button type="button" className="link" onClick={() => onChange(false)}>
        Keep it
      </button>
    </p>
  );
}
