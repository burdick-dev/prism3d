import "./set-target.css";
import { type FormEvent, type RefObject, useEffect, useId, useRef, useState } from "react";
import { actionLabel } from "../data/panel-text";
import type { Choices } from "../data/presets";
import type { Outcome } from "../data/requests";
import { judge, Presets, Stepper, shownValue, stepFrom } from "./set-target-parts";

/**
 * "Set temperature" or "Set speed", which opens to a − value + stepper, the presets, a line about
 * where the value started and how high it goes, and Cancel and the change itself (Figma,
 * Temperature panel). The value starts where `choices` says; the preset it matches is chosen,
 * and a Custom chip shows when it matches none. A refusal stays and says why; a change made
 * closes the panel. While `blocked` says why it cannot open, it shows that instead.
 *
 * Inside a fold that already names it, such as "Details and Set temperature", it is `folded`: it
 * has no row of its own, Cancel folds it, and folding it drops what was typed.
 *
 * Until a value is typed or picked, it shows where `choices` starts, so it follows the printer.
 */
export function SetTarget({
  name,
  unit,
  reading,
  choices,
  blocked,
  folded = false,
  onSet,
  onDone,
}: {
  name: string;
  unit: "°" | "%";
  /** The value now, which says whether the change heats or cools. */
  reading: number;
  choices: Choices;
  blocked?: string | undefined;
  /** In a fold that names it: no row of its own, and always open while the fold is. */
  folded?: boolean;
  onSet: (value: number) => Promise<Outcome>;
  onDone: () => void;
}) {
  const [opened, setOpen] = useState(false);
  const open = folded || opened;
  /** What was typed or picked; until then, where `choices` starts now. */
  const [draft, setEntered] = useState<string | null>(null);
  // A heater found faulty while its setter is open drops what was picked, so it can't come back.
  if (draft !== null && choices.limit === 0) setEntered(null);
  const entered = shownValue(draft, choices);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const body = useId();
  /** False once the panel is gone, so a late answer cannot close a panel opened since. */
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const root = useRef<HTMLDivElement>(null);
  // Back to following the printer, so it opens at what the printer reports then.
  const restart = () => {
    setEntered(null);
    setNotice(null);
  };
  useFoldClosed(root, folded, restart);
  const { valid, whole, low, ready } = judge(entered, choices);
  const move = (by: number) => setEntered(String(stepFrom(whole, by, choices)));
  function close() {
    setOpen(false);
    restart();
    const fold = folded ? root.current?.closest("details") : null;
    if (fold) fold.open = false;
  }
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!ready || busy) return;
    setBusy(true);
    const outcome = await onSet(whole);
    if (!mounted.current) return;
    setBusy(false);
    if (outcome.ok) onDone();
    else setNotice(outcome.notice);
  }
  return (
    <div className="set-target" ref={root}>
      {folded ? null : (
        <SetToggle
          name={name}
          open={open}
          body={body}
          blocked={!!blocked}
          onToggle={() => {
            if (open) return close();
            restart();
            setOpen(true);
          }}
        />
      )}
      {blocked ? <p className="set-note">{blocked}</p> : null}
      {open && !blocked ? (
        <form
          id={body}
          className="set-body"
          aria-label={folded ? name : undefined}
          noValidate
          onSubmit={(event) => void submit(event)}
        >
          <Stepper unit={unit} entered={entered} limit={choices.limit} busy={busy} onEnter={setEntered} onMove={move} />
          <Presets
            chips={choices.chips}
            value={valid ? whole : null}
            busy={busy}
            onPick={(picked) => setEntered(String(picked))}
          />
          <SetNotes note={choices.note} low={low ? choices.floor : null} notice={notice} />
          <SetActions label={ready ? actionLabel(whole, reading, unit) : null} busy={busy} onCancel={close} />
        </form>
      ) : null}
    </div>
  );
}

/** The row that opens and closes the setter, when no fold already names it. */
function SetToggle({
  name,
  open,
  body,
  blocked,
  onToggle,
}: {
  name: string;
  open: boolean;
  body: string;
  blocked: boolean;
  onToggle: () => void;
}) {
  return (
    <button
      type="button"
      className="set-toggle"
      aria-expanded={open}
      aria-controls={body}
      disabled={blocked}
      onClick={onToggle}
    >
      {name}
      <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
        <path d="M4 6l4 4 4-4" />
      </svg>
    </button>
  );
}

/** Calls `onClosed` each time the fold around `root` closes, when the setter is folded. */
function useFoldClosed(root: RefObject<HTMLElement | null>, folded: boolean, onClosed: () => void) {
  const latest = useRef(onClosed);
  latest.current = onClosed;
  useEffect(() => {
    const fold = folded ? root.current?.closest("details") : null;
    if (!fold) return;
    const closed = () => {
      if (!fold.open) latest.current();
    };
    fold.addEventListener("toggle", closed);
    return () => fold.removeEventListener("toggle", closed);
  }, [root, folded]);
}

/**
 * The line under the presets; when the value is between off and the floor (`low`), why that is not
 * offered; and a refusal, which stays and says why.
 */
function SetNotes({ note, low, notice }: { note: string; low: number | null; notice: string | null }) {
  return (
    <>
      <p className="set-note">{note}</p>
      {low != null ? (
        <p className="set-note">{`Nothing between Off and ${low}°: it cannot hold a temperature below what is around it.`}</p>
      ) : null}
      {notice ? <p role="alert">{notice}</p> : null}
    </>
  );
}

/** Cancel, and the change itself once there is one to make. */
function SetActions({ label, busy, onCancel }: { label: string | null; busy: boolean; onCancel: () => void }) {
  return (
    <div className="set-actions">
      <button type="button" onClick={onCancel}>
        Cancel
      </button>
      {label ? (
        <button type="submit" className="primary" disabled={busy}>
          {label}
        </button>
      ) : null}
    </div>
  );
}
