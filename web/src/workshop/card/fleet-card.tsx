import type { ReactNode } from "react";
import type { PersonalPrinter } from "../data/fleet-printer";
import type { Printer } from "../data/printers";
import type { PrinterPowerReading } from "../data/use-power-readings";
import type { PrusaFleet } from "../data/use-prusa-fleet";
import type { PrinterDisclosure } from "./details-disclosure";
import { type CameraSlot, type CardActions, PrinterCard } from "./printer-card";
import { PrusaCard } from "./prusa-card";

// A personal binding can display media, but never receives a workshop control or power handler.
export type FleetCardData =
  | { printer: PersonalPrinter; personal: PrusaFleet }
  | {
      printer: Printer;
      actions?: CardActions | undefined;
      printTotal?: string | undefined;
      powerReading?: PrinterPowerReading | undefined;
      refreshPower: () => void;
    };

export function FleetCard({
  card,
  ...layout
}: {
  card: FleetCardData;
  disclosure?: PrinterDisclosure | undefined;
  cameraSlot?: CameraSlot;
  headerAction?: ReactNode;
}) {
  return "personal" in card ? (
    <PrusaCard printer={card.printer} fleet={card.personal} {...layout} />
  ) : (
    <PrinterCard {...card} {...layout} />
  );
}
