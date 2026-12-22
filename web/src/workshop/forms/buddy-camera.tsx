import { useState } from "react";
import { Field } from "../../ui";
import type { PrusaPrinter } from "../data/use-prusa-fleet";

function privateNetwork(a: number, b: number) {
  return a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
}

/** Accept the documented stream URL or just the IP. Never accept credentials or another source. */
function buddyIp(address: string) {
  const ip = address.trim().replace(/^rtsp:\/\/([\d.]+)(?::554)?\/live$/i, "$1");
  const parts = ip.split(".");
  if (parts.length !== 4 || !parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)) {
    return null;
  }
  const [a = 0, b = 0] = parts.map(Number);
  return privateNetwork(a, b) ? ip : null;
}

export function useBuddyCamera(printer: PrusaPrinter) {
  const saved = printer.camera?.shown;
  const [entered, setEntered] = useState("");
  const [forget, setForget] = useState(false);
  if (printer.can_manage_camera !== true) {
    return {
      invalid: false,
      field: printer.can_manage_camera === false && (
        <p className="hint">Your profile needs workshop admin rights to set up a local Buddy3D camera.</p>
      ),
    };
  }
  if (forget) {
    return {
      invalid: false,
      change: null,
      field: (
        <p>
          The camera will be removed when you save.{" "}
          <button type="button" className="link" onClick={() => setForget(false)}>
            Keep camera
          </button>
        </p>
      ),
    };
  }
  const address = entered.trim();
  const ip = address ? buddyIp(address) : undefined;
  return {
    invalid: ip === null,
    change: ip,
    field: (
      <>
        <Field
          label="Buddy3D camera IP (optional)"
          placeholder={buddyIp(saved ?? "") ?? "192.168.1.72"}
          inputMode="decimal"
          autoComplete="off"
          spellCheck={false}
          value={entered}
          onChange={(event) => setEntered(event.target.value)}
          aria-invalid={ip === null}
          hint={
            ip === null
              ? "Enter the camera’s private IPv4 address, for example 192.168.1.72."
              : "Use the camera’s own Wi-Fi address, not the printer’s. The feed uses unencrypted RTSP on your local network."
          }
        />
        {saved && (
          <p>
            Leave blank to keep the saved camera.{" "}
            <button type="button" className="link danger" onClick={() => setForget(true)}>
              Forget camera
            </button>
          </p>
        )}
      </>
    ),
  };
}
