import { useEffect, useRef, useState } from "react";
import { assignSpool } from "./slot-assign";
import type { SlotPlace } from "./slot-spool";

/**
 * Puts a spool in a slot's place and says how that went. When the dialog that asked has closed
 * meanwhile, the answer changes nothing, so it cannot close a dialog opened after it.
 */
export function useAssign(place: SlotPlace, done: () => void) {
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
    if (!open.current) return;
    setBusy(false);
    setRefusal(refused);
    if (!refused) done();
  };
  return { busy, refusal, assign };
}
