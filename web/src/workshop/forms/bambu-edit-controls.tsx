import { Button } from "../../ui";
import type { BambuControls, DeveloperMode } from "../data/printers";

export function BambuEditControls({
  mode,
  controls,
  staged,
  busy,
  onCheck,
  onManual,
  onMonitor,
}: {
  mode?: DeveloperMode;
  controls?: BambuControls;
  staged: boolean;
  busy: boolean;
  onCheck: () => void;
  onManual: () => void;
  onMonitor: () => void;
}) {
  const text = controlsText(mode, controls);
  return (
    <section className="bambu-edit-controls" aria-label="Controls">
      <h3>Controls</h3>
      <strong>{text.title}</strong>
      <p>{text.detail}</p>
      {staged && <p>Save changes to apply this choice.</p>}
      <div className="bambu-actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={onCheck}>
          Recheck controls
        </Button>
        {mode === "unverified" && controls === "manual" ? (
          <Button type="button" variant="secondary" disabled={busy} onClick={onMonitor}>
            Return to monitoring only
          </Button>
        ) : mode === "unverified" ? (
          <Button type="button" variant="secondary" disabled={busy} onClick={onManual}>
            I checked Developer Mode
          </Button>
        ) : null}
      </div>
    </section>
  );
}

function controlsText(mode: DeveloperMode | undefined, controls: BambuControls | undefined) {
  if (mode === "off") {
    return {
      title: "Monitoring only · Developer Mode is off",
      detail: "Turn on LAN Only and Developer Mode on the printer, then recheck. Prism3D never changes these settings.",
    };
  }
  if (mode === "on") {
    return {
      title: "Developer Mode is on",
      detail: "Prism3D can monitor and control this printer.",
    };
  }
  if (mode === "unverified" && controls === "manual") {
    return {
      title: "Controls enabled manually · Not verified by Prism3D",
      detail:
        "You confirmed LAN Only and Developer Mode on the printer. This applies to this connection and ends if the address, serial number or access code changes, or if a recheck finds Developer Mode off.",
    };
  }
  if (mode === "unverified") {
    return {
      title: "Monitoring only · Developer Mode not verified",
      detail: "This printer does not report Developer Mode. Recheck, or confirm it yourself to allow controls.",
    };
  }
  return {
    title: "Controls not checked for this connection",
    detail: "Recheck controls to find out whether Prism3D can verify Developer Mode.",
  };
}
