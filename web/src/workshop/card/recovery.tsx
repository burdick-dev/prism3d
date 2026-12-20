import "./recovery.css";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { Button } from "../../ui";
import type { RecoveryAction, RecoveryOffer, RecoveryView } from "../data/recovery";
import { canCheck, type useRecovery } from "../data/use-recovery";

const copy: Record<RecoveryAction, { label: string; confirm: string }> = {
  refill_resume: {
    label: "Filament replaced — resume",
    confirm: "Load matching filament before confirming. This asks the printer to resume the print.",
  },
  fixed_resume: {
    label: "Problem fixed — resume",
    confirm: "Fix the reported problem before confirming. This asks the printer to resume the print.",
  },
  extruded_continue: {
    label: "Filament extruded — continue",
    confirm: "Confirm that filament came out of the nozzle. This asks the printer to continue the print.",
  },
  retry_feeding: {
    label: "Retry feeding",
    confirm: "This retries feeding. It doesn’t request print resume.",
  },
  retry_fixed: {
    label: "Retry after fixing",
    confirm: "Fix the reported problem before confirming. This asks the printer to retry the operation.",
  },
  continue_feeding: {
    label: "Filament rechecked — continue feeding",
    confirm: "Check the filament path before confirming. This continues the feeding step, not the print itself.",
  },
};

export function RecoveryChoice({
  offer,
  submit,
}: {
  offer: RecoveryOffer;
  submit: (offer: string, action: RecoveryAction) => void;
}) {
  const [selected, select] = useState<RecoveryAction | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (!selected) trigger.current?.focus();
  }, [selected]);
  return (
    <div className="fault-recovery">
      {selected ? null : <ExtrusionPrompt actions={offer.actions} />}
      <div className="recovery-actions" hidden={!!selected}>
        {offer.actions.map((action, index) => (
          <Button
            key={action}
            type="button"
            variant={index === 0 ? "primary" : "secondary"}
            onClick={(event) => {
              trigger.current = event.currentTarget;
              select(action);
            }}
          >
            {copy[action].label}
          </Button>
        ))}
      </div>
      {selected ? (
        <RecoveryConfirmation
          action={selected}
          onCancel={() => select(null)}
          onConfirm={() => submit(offer.offer, selected)}
        />
      ) : null}
    </div>
  );
}

function ExtrusionPrompt({ actions }: { actions: RecoveryAction[] }) {
  if (!actions.includes("extruded_continue") || !actions.includes("retry_feeding")) return null;
  return (
    <p>
      <strong>Did filament come out of the nozzle?</strong> If it did, continue. If nothing came out, retry feeding.
    </p>
  );
}

function RecoveryConfirmation({
  action,
  onCancel,
  onConfirm,
}: {
  action: RecoveryAction;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const { label, confirm } = copy[action];
  const heading = useRef<HTMLLegendElement>(null);
  const warningId = useId();
  useLayoutEffect(() => heading.current?.focus(), []);
  return (
    <fieldset
      className="recovery-confirm"
      aria-describedby={warningId}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        onCancel();
      }}
    >
      <legend ref={heading} tabIndex={-1}>
        Confirm: {label}?
      </legend>
      <p id={warningId}>{confirm} The printer can move and filament can come out of the nozzle. Keep hands clear.</p>
      <div className="recovery-actions">
        <Button type="button" aria-describedby={warningId} onClick={onConfirm}>
          {label}
        </Button>
        <Button type="button" variant="secondary" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </fieldset>
  );
}

type Recovery = ReturnType<typeof useRecovery>;

export function recoveryMessage(view: RecoveryView) {
  switch (view.state) {
    case "sending":
      return `Sending ${copy[view.action].label.toLowerCase()}…`;
    case "pending":
      return "Request sent. Waiting for the printer to report what happened.";
    case "not_confirmed":
      return `${copy[view.action].label} not confirmed. The printer may already have acted. Check its screen before doing anything else.`;
    case "resumed":
      return "The printer confirmed the print resumed.";
    case "changed":
      return "The printer’s state changed. Check the current job and printer before doing anything else.";
    case "rejected":
      return "The printer rejected the recovery request. Check its guidance before doing anything else.";
    case "stale":
      return "The recovery option is no longer current. No request was sent to the printer.";
    default:
      return null;
  }
}

export function RecoveryStatus({ recovery }: { recovery: Recovery }) {
  return (
    <div className="fault-recovery">
      <p>{recoveryMessage(recovery.view)}</p>
      {recovery.unread ? <p>Printer status could not be read.</p> : null}
      {canCheck(recovery.view) ? (
        <Button type="button" aria-disabled={recovery.checking || undefined} onClick={recovery.check}>
          {recovery.checking ? "Checking printer…" : "Check printer now"}
        </Button>
      ) : null}
    </div>
  );
}
