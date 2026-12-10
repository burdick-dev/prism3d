import { Button } from "../../ui";
import { noDetails } from "../data/details";
import { availableControls, type Control, idle, type Printer } from "../data/printers";
import "./controls.css";
import { type Home, type Jog, JogControl } from "./jog";

/**
 * The buttons a card shows for its printer's current state, with the light's switch at the end. Stop asks first, through `onStop`.
 * Move shows while the printer is idle, on a printer Prism3D can jog. An offline printer's job
 * controls stay, disabled until it is back (Figma, Event workflows).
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
  const off = busy || !can.online;
  const move = can.online && idle(printer) && motion && onJog && onHome ? { motion, onJog, onHome } : null;
  if (!can.pause && !can.resume && !can.stop && !can.light && !move) return null;
  return (
    <div className="actions card-controls">
      {move ? <JogControl motion={move.motion} onJog={move.onJog} onHome={move.onHome} /> : null}
      {can.pause ? (
        <Button type="button" disabled={off} onClick={() => onControl("pause")}>
          Pause
        </Button>
      ) : null}
      {can.resume ? (
        <Button type="button" disabled={off} onClick={() => onControl("resume")}>
          Resume
        </Button>
      ) : null}
      {can.stop ? (
        <Button type="button" variant="secondary" className="stop" disabled={off} onClick={onStop}>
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
          <span aria-hidden="true">Light</span>
          <i aria-hidden="true" />
        </button>
      ) : null}
    </div>
  );
}
