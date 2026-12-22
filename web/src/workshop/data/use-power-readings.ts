import { useCallback, useEffect, useRef, useState } from "react";

type EntityReading = { state: string; unit: string | null };

export type PrinterPowerReading = {
  printer_id: string;
  revision?: string;
  plug_state?: EntityReading | null | undefined;
  power?: EntityReading | null | undefined;
  energy?: EntityReading | null | undefined;
};

type ReadingsByPrinter = Map<string, PrinterPowerReading>;
const refreshEvery = 10_000;
const unavailable: EntityReading = { state: "unavailable", unit: null };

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

function markUnavailable(previous: ReadingsByPrinter | null): ReadingsByPrinter | null {
  if (!previous) return null;
  return new Map(
    [...previous].map(([id, reading]) => [
      id,
      {
        ...reading,
        plug_state: reading.plug_state ? unavailable : reading.plug_state,
        power: reading.power ? unavailable : reading.power,
        energy: reading.energy ? unavailable : reading.energy,
      },
    ]),
  );
}

/** Read one fleet snapshot at a time, independently of printer status and controls. */
export function usePowerReadings() {
  const [readings, setReadings] = useState<ReadingsByPrinter | null>(null);
  const refreshNow = useRef<(() => void) | null>(null);
  const refresh = useCallback(() => refreshNow.current?.(), []);

  useEffect(() => {
    let request: AbortController | undefined;
    let timer: number | undefined;

    async function poll() {
      window.clearTimeout(timer);
      request?.abort();
      const controller = new AbortController();
      request = controller;
      const next = await readPower(controller.signal);
      if (controller.signal.aborted) return;
      // Only a successful snapshot is authoritative about which roles are configured.
      setReadings((previous) => next ?? markUnavailable(previous));
      timer = window.setTimeout(() => void poll(), refreshEvery);
    }

    refreshNow.current = () => void poll();
    void poll();
    return () => {
      refreshNow.current = null;
      request?.abort();
      window.clearTimeout(timer);
    };
  }, []);

  return { readings, refresh };
}
