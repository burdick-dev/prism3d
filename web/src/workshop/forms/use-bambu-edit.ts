import { type FormEvent, useState } from "react";
import type { PrinterDraft } from "../data/bambu-setup";
import type { BambuControls, DeveloperMode, Printer } from "../data/printers";
import { formJson } from "../data/requests";
import { useBambuCheck } from "./use-bambu-check";

type ControlsDraft = {
  /** A refusal blocks saved controls until a successful check, even if the fields are restored. */
  fallback: "saved" | "changed" | "refused";
  mode?: DeveloperMode;
  choice?: BambuControls;
};

// A new observation can withdraw an incompatible staged choice, but never enables controls on its own.
const choiceAfterCheck = {
  on: { unstaged: undefined, monitoring_only: "monitoring_only", manual: undefined, verified: "verified" },
  off: {
    unstaged: "monitoring_only",
    monitoring_only: "monitoring_only",
    manual: "monitoring_only",
    verified: "monitoring_only",
  },
  unverified: {
    unstaged: undefined,
    monitoring_only: "monitoring_only",
    manual: "manual",
    verified: "monitoring_only",
  },
} as const satisfies Record<DeveloperMode, Record<BambuControls | "unstaged", BambuControls | undefined>>;

export function useBambuEdit(printer: Printer) {
  const bambu = useBambuCheck(printer.id);
  // The still-open form must not adopt a newer binding from a fleet refresh.
  const [binding] = useState(() => ({
    address: printer.address,
    serial: printer.serial,
    revision: printer.connection_revision,
  }));
  const [controls, setControls] = useState<ControlsDraft>({ fallback: "saved" });
  const [manual, setManual] = useState(false);
  const saved = printer.connection_revision === binding.revision ? printer : undefined;
  const { observed, choice, status } = controlsForDraft(controls, saved);

  function change(event: FormEvent<HTMLFormElement>) {
    if (!(event.target instanceof HTMLInputElement) || !connectionFields.includes(event.target.name)) return;
    const fallback = connectionChanged(editDraft(event.currentTarget), binding) ? "changed" : "saved";
    setControls((current) => ({ fallback: current.fallback === "refused" ? "refused" : fallback }));
    dismiss();
  }

  async function recheck(draft: PrinterDraft) {
    const found = await bambu.check(scoped(draft));
    if (found === "cancelled") return;
    if (found === "failed") return refused();
    setControls((current) => ({
      fallback: connectionChanged(draft, binding) ? "changed" : "saved",
      mode: found,
      choice: choiceAfterCheck[found][current.choice ?? "unstaged"],
    }));
  }

  function dismiss() {
    setManual(false);
    bambu.dismiss();
  }

  function choose(controls: BambuControls) {
    setControls((current) => ({ ...current, choice: controls }));
    dismiss();
  }

  function saveDraft(form: HTMLFormElement) {
    const draft = scoped(editDraft(form));
    // Do not submit the saved controls as a choice; a new connection without a choice starts in monitoring.
    const selected = choice ?? (connectionChanged(draft, binding) ? "monitoring_only" : undefined);
    if (selected) draft.bambu_controls = selected;
    return draft;
  }

  function scoped(draft: PrinterDraft): PrinterDraft {
    return binding.revision ? { ...draft, connection_revision: binding.revision } : draft;
  }

  function refused() {
    // Losing verification cannot undo a known Off or a staged withdrawal.
    setControls((current) => ({
      fallback: "refused",
      mode: current.mode === "off" ? current.mode : undefined,
      choice: current.choice === "monitoring_only" ? current.choice : undefined,
    }));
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
    status,
    step: bambu.step,
  };
}

function controlsForDraft(draft: ControlsDraft, saved?: Printer) {
  const savedControls = draft.fallback === "saved" ? saved : undefined;
  const observed = draft.mode ?? savedControls?.developer_mode;
  // A fleet poll for the same binding can report Off while a manual choice is staged.
  const choice = observed === "off" && draft.choice === "manual" ? "monitoring_only" : draft.choice;
  return { observed, choice, status: choice ?? savedControls?.bambu_controls };
}

const connectionFields = ["address", "serial", "token"];

export function editDraft(form: HTMLFormElement) {
  return formJson(form, ["forget_token", "forget_camera"]);
}

function connectionChanged(draft: PrinterDraft, saved: Pick<Printer, "address" | "serial">) {
  return (
    String(draft.address).trim() !== saved.address ||
    String(draft.serial ?? "").trim() !== (saved.serial ?? "") ||
    String(draft.token ?? "").trim() !== ""
  );
}
