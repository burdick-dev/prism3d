import { type RefObject, useLayoutEffect, useRef } from "react";
import { useAccess } from "../../access";
import { feedLight } from "../card/feed-controls";
import { FloatingCamera } from "../card/floating-camera";
import type { CardActions } from "../card/printer-card";
import { useWorkshopId } from "../card/prusa-connections";
import { canOperate } from "../data/access";
import type { FleetPrinter } from "../data/fleet-printer";
import type { Printer } from "../data/printers";

export function FleetFloatingViewer({
  printer,
  dock,
  actionsFor,
  camerasButton,
}: {
  printer?: FleetPrinter | undefined;
  dock?: (() => void) | undefined;
  actionsFor: (printer: Printer) => CardActions;
  camerasButton?: RefObject<HTMLButtonElement | null> | undefined;
}) {
  const closed = useRef<string | null>(null);
  const access = useAccess();
  const workshopId = useWorkshopId();
  useLayoutEffect(() => {
    if (printer || !closed.current) return;
    const source = floatingSource(closed.current);
    closed.current = null;
    (source ?? camerasButton?.current)?.focus({ preventScroll: true });
  }, [printer, camerasButton]);

  if (!printer || !dock) return null;
  return (
    <FloatingCamera
      printer={printer}
      light={
        "snapshot" in printer || !canOperate(access, printer, workshopId(printer.id))
          ? null
          : feedLight(printer, actionsFor(printer).onControl)
      }
      onDock={() => {
        if (camerasButton) closed.current = printer.id;
        dock();
      }}
    />
  );
}

function floatingSource(id: string) {
  const tile = document.querySelector(`[data-camera-printer="${CSS.escape(id)}"]`);
  return tile?.querySelector<HTMLElement>('[data-camera-focus="float"], [data-camera-focus="return"]');
}
