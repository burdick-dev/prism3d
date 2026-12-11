import { clockAt } from "../data/card-text";
import type { Printer } from "../data/printers";

/**
 * A paused job's headline (Figma, Event workflows, Paused by a person): "Paused at layer 112" with
 * the time it paused, or "Paused at 19:12" when no layer is reported. Only a pause Prism3D saw has
 * a time. With neither, `null`, and the card shows the time left as it would while printing.
 */
export function pausedHeadline(printer: Printer) {
  const at = printer.paused_at;
  const layer = printer.details?.layer;
  if (layer != null && layer > 0) {
    return (
      <p className="job-left">
        <strong>Paused at layer {layer}</strong>
        {at != null ? <span>{clockAt(at)}</span> : null}
      </p>
    );
  }
  if (at == null) return null;
  return (
    <p className="job-left">
      <strong>Paused at {clockAt(at)}</strong>
    </p>
  );
}

/** "Nozzle held at 220°": whether the printer keeps the nozzle hot while the job is paused. */
export function heldLine(printer: Printer) {
  const toolheads = printer.toolheads ?? [];
  const nozzle = toolheads.find((toolhead) => toolhead.active) ?? (toolheads.length === 1 ? toolheads[0] : undefined);
  const target = nozzle?.target;
  return target != null && target > 0 ? `Nozzle held at ${Math.round(target)}°` : null;
}
