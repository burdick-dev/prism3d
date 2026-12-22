import { useId, useState } from "react";
import type { AirDuct } from "../data/details";
import { notices, type Outcome } from "../data/requests";
import { PrinterGlyph } from "./printer-glyph";

export type SetAirDuct = (mode: number) => Promise<Outcome>;

type Mode = { label: string; accessible: string; tone?: string; glyph?: "snowflake" | "flame" };

const modes: Partial<Record<number, Mode>> = {
  0: { label: "Cooling", accessible: "Air duct: Cooling", tone: "cool", glyph: "snowflake" },
  1: { label: "Heating", accessible: "Air duct: Heating", tone: "heat", glyph: "flame" },
};

/** Keep both mode labels visible and explain the print lock before interaction. */
export function AirDuctSwitch({ duct, idle, onSet }: { duct: AirDuct; idle: boolean; onSet?: SetAirDuct | undefined }) {
  const reasonId = useId();
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const { disabled, lockReason, send } = ductInteraction(idle, busy, onSet);
  const lockDescription = lockReason && reasonId;
  const selectMode = send && ((mode: number) => void choose(send, mode));

  async function choose(send: SetAirDuct, mode: number) {
    setNotice(null);
    setBusy(true);
    const outcome = await send(mode);
    setBusy(false);
    setNotice(outcome.ok ? null : outcome.notice);
  }
  return (
    <div className="air-duct">
      <p className="air-duct-label" aria-hidden="true">
        Air duct
      </p>
      <div className="air-duct-switch">
        {duct.modes.map((mode) => {
          const selected = mode === duct.mode;
          return (
            <DuctOption
              key={mode}
              mode={mode}
              selected={selected}
              lockDescription={lockDescription}
              disabled={disabled}
              onSelect={modeAction(mode, selected, selectMode)}
            />
          );
        })}
      </div>
      <DuctNotice reasonId={reasonId} lockReason={lockReason} notice={notice} />
    </div>
  );
}

type DuctInteraction = { disabled: boolean; lockReason?: string; send?: SetAirDuct };

function ductInteraction(idle: boolean, busy: boolean, onSet?: SetAirDuct): DuctInteraction {
  if (!onSet) return { disabled: true };
  // Unlike a read-only control, a print-locked control stays focusable to explain why it can't be used.
  if (!idle) return { disabled: busy, lockReason: notices.airDuctIdleOnly };
  if (busy) return { disabled: true };
  return { disabled: false, send: onSet };
}

function DuctOption({
  mode,
  selected,
  lockDescription,
  disabled,
  onSelect,
}: {
  mode: number;
  selected: boolean;
  lockDescription?: string | undefined;
  disabled: boolean;
  onSelect?: (() => void) | undefined;
}) {
  const option = modes[mode] ?? { label: `Mode ${mode}`, accessible: `Air duct: mode ${mode}` };
  return (
    <button
      type="button"
      className={option.tone}
      aria-pressed={selected}
      aria-label={option.accessible}
      aria-disabled={Boolean(lockDescription)}
      aria-describedby={lockDescription}
      disabled={disabled}
      onClick={onSelect}
    >
      {option.glyph ? <PrinterGlyph name={option.glyph} /> : null}
      {option.label}
    </button>
  );
}

function modeAction(mode: number, selected: boolean, choose?: (mode: number) => void) {
  if (!choose || selected) return;
  return () => choose(mode);
}

function DuctNotice({
  reasonId,
  lockReason,
  notice,
}: {
  reasonId: string;
  lockReason?: string | undefined;
  notice: string | null;
}) {
  if (lockReason) return <p id={reasonId}>{lockReason}</p>;
  return notice ? <p role="alert">{notice}</p> : null;
}
