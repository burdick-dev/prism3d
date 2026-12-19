import { useId } from "react";

/**
 * The most spools one line adds, as the filament service reads no larger quantity (`MAX_QUANTITY`):
 * a review row is drawn for each spool of a bundle.
 */
export const MAX_SPOOLS = 9_999;

/** The whole number of at least 1 that `text` is, or null for anything else, an empty field too. */
export function countFrom(text: string): number | null {
  const value = Number(text.trim());
  return text.trim() !== "" && Number.isInteger(value) && value >= 1 ? value : null;
}

/** `pack` × `quantity` spools, when they make no more than `MAX_SPOOLS`. */
export const spoolsUpTo = (pack: number, quantity: number) => (pack * quantity <= MAX_SPOOLS ? pack * quantity : null);

type Props = { label: string; value: string; onChange: (value: string) => void };

/**
 * A count to step down or up, or to type (Figma 729:246, 785:6583): from 1 to `MAX_SPOOLS`. While the
 * field is empty or not a count, − and + set it to 1.
 */
export function Stepper({ label, value, onChange }: Props) {
  const id = useId();
  const count = countFrom(value);
  const step = (by: number) => onChange(count === null ? "1" : String(Math.max(1, count + by)));
  return (
    <div className="invoice-stepper">
      <label htmlFor={id}>{label}</label>
      <div className="invoice-stepper-controls">
        <button
          type="button"
          aria-label={`Decrease ${label}`}
          disabled={count !== null && count <= 1}
          onClick={() => step(-1)}
        >
          −
        </button>
        <input
          id={id}
          type="number"
          inputMode="numeric"
          min={1}
          step={1}
          value={value}
          aria-invalid={count === null}
          onChange={(event) => onChange(event.target.value)}
        />
        <button type="button" aria-label={`Increase ${label}`} onClick={() => step(1)}>
          +
        </button>
      </div>
    </div>
  );
}
