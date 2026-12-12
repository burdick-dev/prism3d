import { useEffect, useState } from "react";

type EntityReading = { state: string; unit: string | null };

export type PrinterPowerReading = {
  printer_id: string;
  plug_state?: EntityReading | null;
  power?: EntityReading | null;
  energy?: EntityReading | null;
};

type ReadingsByPrinter = Map<string, PrinterPowerReading>;
const refreshEvery = 10_000;

async function readPower(signal: AbortSignal): Promise<ReadingsByPrinter | null> {
  try {
    const response = await fetch("/api/home-assistant/power/readings", { credentials: "same-origin", signal });
    if (!response.ok) return null;
    const { readings } = (await response.json()) as { readings: PrinterPowerReading[] };
    return new Map(readings.map((reading) => [reading.printer_id, reading]));
  } catch {
    return null;
  }
}

/** Read one fleet snapshot at a time, independently of printer status and controls. */
export function usePowerReadings() {
  const [readings, setReadings] = useState<ReadingsByPrinter | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    let timer: number | undefined;

    async function refresh() {
      const next = await readPower(controller.signal);
      if (controller.signal.aborted) return;
      // A failed request can't tell us what is live. Don't present the old snapshot as current.
      setReadings(next);
      timer = window.setTimeout(() => void refresh(), refreshEvery);
    }

    void refresh();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, []);

  return readings;
}
