import { useEffect, useRef, useState } from "react";
import { checkBambu, type PrinterDraft } from "../data/bambu-setup";
import type { DeveloperMode } from "../data/printers";

type Result = { kind: "result"; mode: DeveloperMode; draft: PrinterDraft };
type Step = { kind: "fields" } | { kind: "checking" } | Result;

export function useBambuCheck(id?: string) {
  const [step, setStep] = useState<Step>({ kind: "fields" });
  const [notice, setNotice] = useState<string | null>(null);
  const pending = useRef<AbortController | null>(null);

  useEffect(() => () => pending.current?.abort(), []);

  function dismiss() {
    pending.current?.abort();
    pending.current = null;
    setNotice(null);
    setStep({ kind: "fields" });
  }

  async function check(draft: PrinterDraft) {
    if (pending.current) return "cancelled";
    const controller = new AbortController();
    pending.current = controller;
    setNotice(null);
    setStep({ kind: "checking" });
    const outcome = await checkBambu(draft, controller.signal, id);
    if (controller.signal.aborted) return "cancelled";
    pending.current = null;
    if (outcome.mode) {
      setStep({ kind: "result", mode: outcome.mode, draft });
      return outcome.mode;
    }
    setNotice(outcome.notice);
    setStep({ kind: "fields" });
    return "failed";
  }

  return { check, dismiss, notice, step };
}
