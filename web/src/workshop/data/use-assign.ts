import { useEffect, useRef, useState } from "react";
import { assignSpool } from "./slot-assign";
import type { SlotPlace } from "./slot-spool";

/**
 * Puts a spool in a slot's place and says how that went. `assigned` is told of every success, so
 * the slot shows it; `close` only while the dialog that asked is still open, so a late answer
 * cannot close a dialog opened after it.
 */
export function useAssign(place: SlotPlace, then: { assigned: () => void; close: () => void }) {
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);
  const assign = async (code: string) => {
    setBusy(true);
    const refused = await assignSpool(code, place);
    if (!refused) then.assigned();
    if (!open.current) return;
    setBusy(false);
    setRefusal(refused);
    if (!refused) then.close();
  };
  return { busy, refusal, assign };
}
