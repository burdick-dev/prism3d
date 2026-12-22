import { Button } from "../../ui";
import { bambuControlCopy } from "../data/bambu-control-copy";
import type { BambuControls, DeveloperMode } from "../data/printers";

type EditControlState = DeveloperMode | "manual" | "unchecked";
type StatusCopy = { title: string; detail: string };
type EditControlView = StatusCopy & { choice?: { action: "monitor" | "manual"; label: string } };

function statusTitle({ title, detail }: StatusCopy) {
  return `${title} · ${detail}`;
}

const views: Record<EditControlState, EditControlView> = {
  on: bambuControlCopy.verified,
  off: {
    title: statusTitle(bambuControlCopy.off),
    detail: "Turn on LAN Only and Developer Mode on the printer, then recheck. Prism3D never changes these settings.",
  },
  manual: {
    title: statusTitle(bambuControlCopy.manual),
    detail:
      "You confirmed LAN Only and Developer Mode on the printer. This applies to this connection and ends if the address, serial number or access code changes, or if a recheck finds Developer Mode off.",
    choice: { action: "monitor", label: "Return to monitoring only" },
  },
  unverified: {
    title: statusTitle(bambuControlCopy.unverified),
    detail: "This printer does not report Developer Mode. Recheck, or confirm it yourself to allow controls.",
    choice: { action: "manual", label: bambuControlCopy.manualAction },
  },
  unchecked: {
    title: "Controls not checked for this connection",
    detail: "Recheck controls to find out whether Prism3D can verify Developer Mode.",
  },
};

function editControlState(mode?: DeveloperMode, controls?: BambuControls): EditControlState {
  if (mode === "unverified" && controls === "manual") return "manual";
  return mode ?? "unchecked";
}

export function BambuEditControls({
  mode,
  controls,
  staged,
  busy,
  onCheck,
  onManual,
  onMonitor,
}: {
  mode?: DeveloperMode | undefined;
  controls?: BambuControls | undefined;
  staged: boolean;
  busy: boolean;
  onCheck: () => void;
  onManual: () => void;
  onMonitor: () => void;
}) {
  const { title, detail, choice } = views[editControlState(mode, controls)];
  const handlers = { monitor: onMonitor, manual: onManual };
  return (
    <section className="bambu-edit-controls" aria-label="Controls">
      <h3>Controls</h3>
      <strong>{title}</strong>
      <p>{detail}</p>
      {staged && <p>Save changes to apply this choice.</p>}
      <div className="bambu-actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={onCheck}>
          Recheck controls
        </Button>
        {choice && (
          <Button type="button" variant="secondary" disabled={busy} onClick={handlers[choice.action]}>
            {choice.label}
          </Button>
        )}
      </div>
    </section>
  );
}
