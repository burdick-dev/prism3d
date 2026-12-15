import { useEffect, useRef, useState } from "react";
import type { SlotPlace } from "../data/slot-spool";

/**
 * What a slot's details keep while a spool is being assigned to it: the place the dialog is open
 * for, a count of the spools assigned, which makes the details read their answer again, and the
 * `wrap` around the slot, whose button gets focus back once the dialog is gone, however it closed
 * (the details closed when focus moved into it, and a modal dialog keeps the slot inert).
 */
export function useAssigning() {
  const [assigning, setAssigning] = useState<SlotPlace | null>(null);
  const [assigned, setAssigned] = useState(0);
  const wrap = useRef<HTMLSpanElement>(null);
  const was = useRef(false);
  useEffect(() => {
    if (assigning) was.current = true;
    else if (was.current) {
      was.current = false;
      wrap.current?.querySelector<HTMLButtonElement>("button.slot")?.focus();
    }
  }, [assigning]);
  return { assigning, setAssigning, assigned, assignedOne: () => setAssigned((count) => count + 1), wrap };
}
