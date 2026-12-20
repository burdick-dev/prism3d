import "./camera-overlay.css";
import type { ReactNode } from "react";
import type { FeedLight } from "../card/feed-controls";
import { reachLabel } from "../card/job-state";
import { LightAction } from "../card/light-action";
import { type FleetPrinter, type PersonalPrinter, snapshotTimeLeft } from "../data/fleet-printer";
import { formatLeft, type Printer, progressPercent, reach, secondsLeft } from "../data/printers";

function cameraStatus(printer: FleetPrinter) {
  if ("snapshot" in printer) return printer.reading;
  const tone = reach(printer);
  const label = printer.details?.preparing && tone === "printing" ? "Preparing" : reachLabel(tone);
  return { tone, label };
}

/** The name and state at the top left; tile callers can put notices underneath. */
export function CameraIdentity({ printer, children }: { printer: FleetPrinter; children?: ReactNode }) {
  const { tone, label } = cameraStatus(printer);
  return (
    <div className="camera-identity" data-state={tone}>
      <div className="camera-identity-pill">
        <i aria-hidden="true" />
        {/* biome-ignore lint/a11y/noNoninteractiveTabindex: Camera tiles start keyboard navigation at the printer's name. */}
        <h2 title={printer.name} tabIndex={0}>
          {printer.name}
        </h2>
        <span>{label}</span>
      </div>
      {children}
    </div>
  );
}

function joinFacts(...facts: (string | null | undefined)[]) {
  return facts.filter(Boolean).join(" · ");
}

function jobDetail(printer: Printer) {
  const { layer, total_layers: total } = printer.details ?? {};
  const layers = layer != null && total != null ? `Layer ${layer} of ${total}` : null;
  return joinFacts(printer.job_name?.trim(), layers);
}

function snapshotFacts({ remaining, progress, snapshot }: PersonalPrinter) {
  return {
    headline:
      joinFacts(progress == null ? null : `${progress}%`, remaining == null ? null : snapshotTimeLeft(remaining)) ||
      "Buddy3D",
    detail: `Prusa Connect · Last checked ${new Date(snapshot.checked_at).toLocaleString()}`,
    progress,
  };
}

function jobFacts(printer: Printer) {
  const state = reach(printer);
  if (state === "idle") return { headline: "Ready to print", detail: "No active job", progress: null };
  if (state === "offline") return { headline: "Not reporting", detail: "", progress: null };
  const detail = jobDetail(printer);
  const preparing = state === "printing" && printer.details?.preparing;
  if (preparing) return { headline: preparing, detail, progress: null };
  const progress = progressPercent(printer);
  const left = secondsLeft(printer);
  const time = left == null ? null : formatLeft(left).replace(/ m\b/, " min");
  return {
    progress,
    headline: joinFacts(progress == null ? null : `${progress}%`, time) || reachLabel(state),
    detail,
  };
}

/** The shared bottom overlay. The light only runs a command when activated. */
export function CameraPrintOverlay({ printer, light }: { printer: FleetPrinter; light: FeedLight }) {
  const { headline, detail, progress } = "snapshot" in printer ? snapshotFacts(printer) : jobFacts(printer);
  return (
    <div className="camera-print-overlay">
      <div className="camera-print-facts">
        <p className="camera-print-headline">{headline}</p>
        {detail ? (
          <p className="camera-print-detail" title={detail}>
            {detail}
          </p>
        ) : null}
      </div>
      {light ? (
        <LightAction name="Light" on={light.on} disabled={light.disabled} onToggle={light.onToggle} camera />
      ) : null}
      {progress != null ? (
        <div
          className="camera-print-progress"
          role="progressbar"
          aria-label="Job progress"
          aria-valuenow={progress}
          aria-valuemin={0}
          aria-valuemax={100}
        >
          <span style={{ width: `${progress}%` }} />
        </div>
      ) : null}
    </div>
  );
}
