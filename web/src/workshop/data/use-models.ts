import { useEffect, useState } from "react";
import type { PrinterModel } from "./printers";

/** The models a printer can be, once. `null` while loading; empty when they could not be read. */
export function useModels() {
  const [models, setModels] = useState<PrinterModel[] | null>(null);
  useEffect(() => {
    fetch("/api/printer-models", { credentials: "same-origin" })
      .then((response) => (response.ok ? (response.json() as Promise<PrinterModel[]>) : []))
      .then(setModels)
      .catch(() => setModels([]));
  }, []);
  return models;
}
