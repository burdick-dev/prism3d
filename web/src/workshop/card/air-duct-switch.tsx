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
export function AirDuctSwitch({ duct, idle, onSet }: { duct: AirDuct; idle: boolean; onSet?: SetAirDuct }) {
  const reasonId = useId();
  const lockDescription = !idle && onSet ? reasonId : undefined;
  const selectMode = idle && onSet ? choose : undefined;
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  async function choose(mode: number) {
    if (!onSet) return;
    setNotice(null);
    setBusy(true);
    const outcome = await onSet(mode);
    setBusy(false);
    setNotice(outcome.ok ? null : outcome.notice);
  }
  return (
    <div className="air-duct">
      <p className="air-duct-label" aria-hidden="true">
        Air duct
      </p>
      <div className="air-duct-switch">
        {duct.modes.map((mode) => (
          <DuctOption
            key={mode}
            mode={mode}
            selected={mode === duct.mode}
            lockDescription={lockDescription}
            disabled={busy || !onSet}
            onSelect={modeAction(mode, duct.mode, selectMode)}
          />
        ))}
      </div>
      <DuctNotice lockDescription={lockDescription} notice={notice} />
    </div>
  );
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
  lockDescription?: string;
  disabled: boolean;
  onSelect?: () => void;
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

function modeAction(mode: number, selected: number, choose?: (mode: number) => Promise<void>) {
  if (!choose || mode === selected) return;
  return () => void choose(mode);
}

function DuctNotice({ lockDescription, notice }: { lockDescription?: string; notice: string | null }) {
  if (lockDescription) return <p id={lockDescription}>{notices.airDuctIdleOnly}</p>;
  return notice ? <p role="alert">{notice}</p> : null;
}
