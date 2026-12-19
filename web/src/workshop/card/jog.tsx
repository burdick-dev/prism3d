import "./jog.css";
import { type CSSProperties, type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from "react";
import type { Motion } from "../data/details";
import type { Axis } from "../data/printer-api";
import type { Outcome } from "../data/requests";
import { notices } from "../data/requests";
import { usePlacement } from "./placement";

export type Jog = (axis: Axis, distance: number) => Promise<Outcome>;
export type Home = () => Promise<Outcome>;

/** The arrows, each with the axis it moves, its direction, and its accessible name. */
type Arrow = { axis: Axis; sign: 1 | -1; name: string; glyph: string; area: string };

const arrows: Arrow[] = [
  { axis: "y", sign: 1, name: "Y plus", glyph: "↑", area: "y-plus" },
  { axis: "x", sign: -1, name: "X minus", glyph: "←", area: "x-minus" },
  { axis: "x", sign: 1, name: "X plus", glyph: "→", area: "x-plus" },
  { axis: "y", sign: -1, name: "Y minus", glyph: "↓", area: "y-minus" },
  { axis: "z", sign: 1, name: "Z up", glyph: "↑", area: "z-up" },
  { axis: "z", sign: -1, name: "Z down", glyph: "↓", area: "z-down" },
  { axis: "e", sign: -1, name: "Retract", glyph: "↑", area: "e-up" },
  { axis: "e", sign: 1, name: "Extrude", glyph: "↓", area: "e-down" },
];

/**
 * The Move button and its panel (Figma frame 24), only while the printer is idle. Each arrow
 * sends one move of the chosen step; until the printer reports an axis homed only Home moves it,
 * and extruding waits for a hot nozzle. Escape, or a press outside, closes the panel.
 */
export function JogControl({
  motion,
  onJog,
  onHome,
  disabled = false,
}: {
  motion: Motion;
  onJog: Jog;
  onHome: Home;
  disabled?: boolean;
}) {
  const [step, setStep] = useState(() => (motion.steps.includes(10) ? 10 : (motion.steps[0] ?? 1)));
  const [sending, setSending] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  async function send(request: () => Promise<Outcome>) {
    if (sending || disabled) return;
    setSending(true);
    setNotice(null);
    const outcome = await request();
    setSending(false);
    if (!outcome.ok) setNotice(outcome.notice);
  }
  return (
    <MoveDisclosure disabled={disabled} onTrigger={() => setNotice(null)}>
      <JogPad
        motion={motion}
        busy={sending}
        step={step}
        onStep={setStep}
        onJog={(axis, distance) => void send(() => onJog(axis, distance))}
        onHome={() => void send(onHome)}
      />
      {notice ? <p role="alert">{notice}</p> : null}
    </MoveDisclosure>
  );
}

/** The trigger and popover share visibility, while a temporary lock leaves their open state alone. */
function MoveDisclosure({
  disabled,
  onTrigger,
  children,
}: {
  disabled: boolean;
  onTrigger: () => void;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const expanded = open && !disabled;
  const anchor = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const { shift, flipped, room } = usePlacement(expanded, panel, "above");

  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (!anchor.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);

  function close() {
    setOpen(false);
    trigger.current?.focus();
  }
  function onKey(event: KeyboardEvent) {
    if (event.key === "Escape" && open) {
      event.stopPropagation();
      close();
    }
  }
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: Escape is handled once for the button and its panel.
    <div ref={anchor} className="jog-anchor" onKeyDown={onKey}>
      <button
        ref={trigger}
        type="button"
        className="jog-open"
        aria-expanded={expanded}
        disabled={disabled}
        onClick={() => {
          onTrigger();
          setOpen((wasOpen) => !wasOpen);
        }}
      >
        Move
      </button>
      {expanded ? (
        <div
          ref={panel}
          role="dialog"
          aria-label="Move the toolhead"
          className={flipped ? "jog-panel below" : "jog-panel"}
          style={{ "--shift": `${shift}px`, "--room": room === undefined ? undefined : `${room}px` } as CSSProperties}
        >
          <h4>Move the toolhead</h4>
          {children}
        </div>
      ) : null}
    </div>
  );
}

/** The arrows around Home, Z and E beside them, the notes on what waits, and the step choice. */
function JogPad({
  motion,
  busy,
  step,
  onStep,
  onJog,
  onHome,
}: {
  motion: Motion;
  /** A move is on its way. The buttons say so but keep focus, so a keyboard user can press again. */
  busy: boolean;
  step: number;
  onStep: (step: number) => void;
  onJog: (axis: Axis, distance: number) => void;
  onHome: () => void;
}) {
  const homed = ["x", "y", "z"].every((axis) => motion.homed.includes(axis));
  const offered = (arrow: Arrow) => (arrow.axis === "e" ? motion.can_extrude : motion.homed.includes(arrow.axis));
  return (
    <>
      <div className="jog-pad">
        {arrows.map((arrow) => (
          <button
            key={arrow.name}
            type="button"
            aria-label={arrow.name}
            style={{ gridArea: arrow.area }}
            disabled={!offered(arrow)}
            aria-disabled={busy || undefined}
            onClick={() => onJog(arrow.axis, arrow.sign * step)}
          >
            <span aria-hidden="true">{arrow.glyph}</span>
          </button>
        ))}
        <button
          type="button"
          aria-label="Home"
          className={homed ? "home" : "home first"}
          style={{ gridArea: "home" }}
          aria-disabled={busy || undefined}
          onClick={onHome}
        >
          <span aria-hidden="true">⌂</span>
        </button>
        <span aria-hidden="true" style={{ gridArea: "z" }}>
          Z
        </span>
        <span aria-hidden="true" style={{ gridArea: "e" }}>
          E
        </span>
      </div>
      {homed ? null : <p className="jog-note">{notices.notHomed}</p>}
      {motion.can_extrude ? null : (
        <p className="jog-note">
          {motion.extrude_from == null
            ? "Extrude and retract need the nozzle hot enough to extrude."
            : `Extrude and retract need the nozzle at ${motion.extrude_from}° or more.`}
        </p>
      )}
      <fieldset className="jog-steps">
        <legend>Step (mm)</legend>
        {motion.steps.map((size) => (
          <button key={size} type="button" aria-pressed={size === step} onClick={() => onStep(size)}>
            {size}
          </button>
        ))}
      </fieldset>
    </>
  );
}
