import { type FormEvent, useState } from "react";
import type { PrinterDraft } from "../data/bambu-setup";
import type { BambuControls, DeveloperMode, Printer } from "../data/printers";
import { formJson } from "../data/requests";
import { useBambuCheck } from "./use-bambu-check";

type ControlsDraft = {
  /** A refusal blocks saved controls until a successful check, even if the fields are restored. */
  fallback: "saved" | "changed" | "refused";
  fleetMode?: DeveloperMode;
  fleetVersion: number;
  mode?: DeveloperMode;
  choice?: BambuControls;
  confirming?: boolean;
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
  const saved = printer.connection_revision === binding.revision ? printer : undefined;
  const [controls, setControls] = useControlsDraft(saved?.developer_mode);
  const { choice, fleetVersion } = controls;
  const savedControls = controls.fallback === "saved" ? saved : undefined;
  const observed = controls.mode ?? savedControls?.developer_mode;
  const manual = controls.confirming === true && observed === "unverified";

  function change(event: FormEvent<HTMLFormElement>) {
    if (!(event.target instanceof HTMLInputElement) || !connectionFields.includes(event.target.name)) return;
    const fallback = draftBinding(editDraft(event.currentTarget), binding);
    setControls(({ fleetMode, fleetVersion, fallback: previous }) => ({
      fleetMode,
      fleetVersion,
      fallback: previous === "refused" ? previous : fallback,
    }));
    dismiss();
  }

  async function recheck(draft: PrinterDraft) {
    const found = await bambu.check(scoped(draft));
    if (found === "cancelled") return;
    if (found === "failed") return refused();
    const fallback = draftBinding(draft, binding);
    setControls((current) => afterRecheck(current, fallback, found, fleetVersion));
  }

  function setManual(confirming: boolean) {
    setControls((current) => ({ ...current, confirming: confirming && observed === "unverified" }));
  }

  function dismiss() {
    setManual(false);
    bambu.dismiss();
  }

  function choose(selected: BambuControls) {
    if (selected === "manual" && !manual) return;
    setControls((current) => ({ ...current, choice: selected }));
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
    setControls(afterRefusal);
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
    status: choice ?? savedControls?.bambu_controls,
    step: editStep(bambu.step, observed),
  };
}

function useControlsDraft(fleetMode?: DeveloperMode) {
  const [draft, setDraft] = useState<ControlsDraft>({ fallback: "saved", fleetMode, fleetVersion: 0 });
  // Polling an unchanged snapshot does not supersede a check.
  if (fleetMode !== draft.fleetMode) setDraft(afterFleetTransition(draft, fleetMode));
  return [draft, setDraft] as const;
}

function afterFleetTransition(draft: ControlsDraft, fleetMode?: DeveloperMode): ControlsDraft {
  const next = { ...draft, fleetMode };
  if (fleetMode === "on" || fleetMode === "off") return afterConclusiveFleetReport(next, fleetMode);
  return next;
}

function afterConclusiveFleetReport(draft: ControlsDraft, mode: "on" | "off"): ControlsDraft {
  const next = { ...draft, fleetVersion: draft.fleetVersion + 1 };
  if (draft.fallback !== "saved") return next;
  return {
    ...next,
    mode: undefined,
    choice: draft.choice && choiceAfterCheck[mode][draft.choice],
    confirming: false,
  };
}

function afterRecheck(
  current: ControlsDraft,
  fallback: "saved" | "changed",
  found: DeveloperMode,
  fleetVersion: number,
): ControlsDraft {
  // A same-binding check cannot overwrite a conclusive fleet report that arrived while it was in flight.
  if (fallback === "saved" && current.fleetVersion !== fleetVersion) {
    return { ...current, fallback, mode: undefined };
  }
  return { ...current, fallback, mode: found, choice: choiceAfterCheck[found][current.choice ?? "unstaged"] };
}

function afterRefusal(current: ControlsDraft): ControlsDraft {
  // Losing verification cannot undo a known Off or a staged withdrawal.
  return {
    ...current,
    fallback: "refused",
    mode: current.mode === "off" ? current.mode : undefined,
    choice: current.choice === "monitoring_only" ? current.choice : undefined,
    confirming: false,
  };
}

function editStep(step: ReturnType<typeof useBambuCheck>["step"], observed?: DeveloperMode) {
  if (step.kind !== "result") return step;
  return observed ? { ...step, mode: observed } : { kind: "fields" as const };
}

const connectionFields = ["address", "serial", "token"];

export function editDraft(form: HTMLFormElement) {
  const draft = formJson(form, ["forget_token", "forget_camera"]);
  if (draft.camera_source === "specific") draft.camera_source = `uid:${draft.camera_uid}`;
  // An unrelated edit from a stale tab must not turn a disabled feed back on.
  if (draft.camera_source === draft.initial_camera_source) delete draft.camera_source;
  delete draft.initial_camera_source;
  delete draft.camera_uid;
  return draft;
}

function connectionChanged(draft: PrinterDraft, saved: Pick<Printer, "address" | "serial">) {
  return (
    String(draft.address).trim() !== saved.address ||
    String(draft.serial ?? "").trim() !== (saved.serial ?? "") ||
    String(draft.token ?? "").trim() !== ""
  );
}

function draftBinding(draft: PrinterDraft, saved: Pick<Printer, "address" | "serial">) {
  return connectionChanged(draft, saved) ? "changed" : "saved";
}
