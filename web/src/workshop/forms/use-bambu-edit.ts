import { type FormEvent, useState } from "react";
import type { PrinterDraft } from "../data/bambu-setup";
import type { BambuControls, DeveloperMode, Printer } from "../data/printers";
import { formJson } from "../data/requests";
import { useBambuCheck } from "./use-bambu-check";

export function useBambuEdit(printer: Printer) {
  const bambu = useBambuCheck(printer.id);
  // The still-open form must not adopt a newer binding from a fleet refresh.
  const [revision] = useState(() => printer.connection_revision);
  const [changed, setChanged] = useState(false);
  const [mode, setMode] = useState<DeveloperMode>();
  const [choice, setChoice] = useState<BambuControls>();
  const [needsCheck, setNeedsCheck] = useState(false);
  const [manual, setManual] = useState(false);

  function change(event: FormEvent<HTMLFormElement>) {
    if (!(event.target instanceof HTMLInputElement) || !connectionFields.includes(event.target.name)) return;
    setChanged(connectionChanged(editDraft(event.currentTarget), printer));
    setMode(undefined);
    setChoice(undefined);
    bambu.dismiss();
  }

  async function recheck(draft: PrinterDraft) {
    const found = await bambu.check(scoped(draft));
    if (found === "cancelled") return;
    if (found === "failed") return refused();
    setNeedsCheck(false);
    setMode(found);
    // Never present a previous enabling choice once a newer check contradicts it.
    if (found === "off" || (found === "unverified" && choice === "verified")) setChoice("monitoring_only");
    if (found === "on" && choice === "manual") setChoice(undefined);
  }

  function dismiss() {
    setManual(false);
    bambu.dismiss();
  }

  function choose(controls: BambuControls) {
    setChoice(controls);
    dismiss();
  }

  const observed = mode ?? (changed || needsCheck ? undefined : printer.developer_mode);
  const controls = choice ?? (changed || needsCheck ? undefined : printer.bambu_controls);

  function saveDraft(form: HTMLFormElement) {
    const draft = editDraft(form);
    const different = connectionChanged(draft, printer);
    // An actual connection change never reuses consent from the saved connection; an explicit check
    // and choice on this draft can still authorize it. The server revalidates either way.
    const requested = choice === "manual" && observed === "off" ? "monitoring_only" : choice;
    const selected = requested ?? (different ? "monitoring_only" : undefined);
    return scoped(selected ? { ...draft, bambu_controls: selected } : draft);
  }

  function scoped(draft: PrinterDraft): PrinterDraft {
    return revision ? { ...draft, connection_revision: revision } : draft;
  }

  function refused() {
    setChoice((current) => (current === "monitoring_only" ? current : undefined));
    setMode((current) => (current === "off" ? current : undefined));
    setNeedsCheck(true);
  }

  return {
    change,
    choose,
    dismiss,
    manual,
    notice: bambu.notice,
    observed,
    refused,
    recheck,
    saveDraft,
    setManual,
    staged: choice !== undefined,
    status: controls,
    step: bambu.step,
  };
}

const connectionFields = ["address", "serial", "token"];

export function editDraft(form: HTMLFormElement) {
  return formJson(form, ["forget_token", "forget_camera"]);
}

function connectionChanged(draft: PrinterDraft, printer: Printer) {
  return (
    String(draft.address).trim() !== printer.address ||
    String(draft.serial ?? "").trim() !== (printer.serial ?? "") ||
    String(draft.token ?? "").trim() !== ""
  );
}
