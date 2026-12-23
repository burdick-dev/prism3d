import "./preparation-check.css";
import { useAccess } from "../../access";
import type { Printer, Reach } from "../data/printers";

const unable = { label: "Unable to compare", warning: true };
const outcomes = {
  checking: { label: "Checking plate…", warning: false },
  change: { label: "Possible obstruction", warning: true },
  match: { label: "No obvious change", warning: false },
  lighting: unable,
  proportions: unable,
  alignment: unable,
  unavailable: unable,
} satisfies Record<NonNullable<Printer["preparation_result"]>, { label: string; warning: boolean }>;

export function PreparationCheck({ printer, state }: { printer: Printer; state: Reach }) {
  const { role } = useAccess();
  const { preparation_result, details } = printer;
  if (role !== "admin" || state !== "printing" || !details?.preparing || details.layer !== 0) return null;
  const outcome = preparation_result && outcomes[preparation_result];
  return (
    <div role="status" aria-label="Automatic plate check">
      {outcome && (
        <p className="preparation-check" data-result={preparation_result} data-warning={outcome.warning}>
          <strong>{outcome.label}</strong> · Keep clear while the printer is running. Inspect in person when safe.
        </p>
      )}
    </div>
  );
}
