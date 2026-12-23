// Whether the person has chosen a model for reading invoices (ADR 0027), as Add from invoice says
// before a file is chosen. It never names the model or its provider.
import { useEffect, useState } from "react";
import { readChoices } from "../../settings/invoice-models/api";

/** True when a preferred invoice model is chosen, false when none is, null until known or unreadable. */
export function useInvoiceModelChosen(enabled: boolean): boolean | null {
  const [chosen, setChosen] = useState<boolean | null>(null);
  useEffect(() => {
    if (!enabled) return;
    const reading = new AbortController();
    void readChoices(reading.signal).then((read) => {
      if (!reading.signal.aborted) setChosen(read.ok ? read.data.preferred !== null : null);
    });
    return () => reading.abort();
  }, [enabled]);
  return chosen;
}
