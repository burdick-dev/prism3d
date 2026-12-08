import { Button } from "../../ui";
import { noDetails } from "../data/details";
import { availableControls, type Control, idle, type Printer } from "../data/printers";
import "./controls.css";
import { type Home, type Jog, JogControl } from "./jog";

/**
 * The buttons a card shows for its printer's current state. Stop asks first, through `onStop`.
 * Move shows while the printer is idle, on a printer Prism3D can jog.
 */
export function CardControls({
  printer,
  busy,
  onControl,
  onStop,
  onJog,
  onHome,
}: {
  printer: Printer;
  busy: boolean;
  onControl: (control: Control) => void;
  onStop: () => void;
  onJog?: Jog;
  onHome?: Home;
}) {
  const can = availableControls(printer);
  const motion = (printer.details ?? noDetails).motion;
  const move = can.online && idle(printer) && motion && onJog && onHome ? { motion, onJog, onHome } : null;
  if (!can.pause && !can.resume && !can.stop && !can.light && !move) return null;
  return (
    <div className="actions card-controls">
      {move ? <JogControl motion={move.motion} onJog={move.onJog} onHome={move.onHome} /> : null}
      {can.pause ? (
        <Button type="button" disabled={busy} onClick={() => onControl("pause")}>
          Pause
        </Button>
      ) : null}
      {can.resume ? (
        <Button type="button" disabled={busy} onClick={() => onControl("resume")}>
          Resume
        </Button>
      ) : null}
      {can.stop ? (
        <Button type="button" variant="secondary" className="stop" disabled={busy} onClick={onStop}>
          Stop
        </Button>
      ) : null}
      {can.light ? (
        <button
          type="button"
          role="switch"
          aria-checked={printer.light_on === true}
          aria-label={`Light on ${printer.name}`}
          className="light"
          disabled={busy}
          onClick={() => onControl(printer.light_on ? "light_off" : "light_on")}
        >
          <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <path
              d="M5.5 11.5h5M6.5 14h3M8 2a4 4 0 0 0-2.4 7.2c.5.4.9 1 .9 1.6V11h3v-.2c0-.6.4-1.2.9-1.6A4 4 0 0 0 8 2z"
              stroke="currentColor"
              strokeWidth="1.4"
              strokeLinejoin="round"
            />
          </svg>
          {printer.light_on ? "Light on" : "Light off"}
        </button>
      ) : null}
    </div>
  );
}
