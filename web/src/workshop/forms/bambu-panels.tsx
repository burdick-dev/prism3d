import "./forms.css";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Button, PageHeader } from "../../ui";
import { bambuControlCopy } from "../data/bambu-control-copy";
import type { BambuControls, DeveloperMode } from "../data/printers";

type ResultView = {
  title: string;
  detail: string;
  callout?: ReactNode;
  followUp?: { action: "retry" | "manual"; label: string };
  choice: { controls: Exclude<BambuControls, "manual">; add: string; edit: string };
};

const continueMonitoring = "Continue monitoring only";

const results: Record<DeveloperMode, ResultView> = {
  on: {
    ...bambuControlCopy.verified,
    choice: { controls: "verified", add: "Save printer", edit: "Use verified controls" },
  },
  off: {
    title: bambuControlCopy.off.detail,
    detail: "Prism3D can monitor this printer, but the printer will not accept controls.",
    callout: (
      <p className="bambu-callout off">
        To use controls, turn on LAN Only and Developer Mode on the printer, then check again. Prism3D never changes
        these settings.
      </p>
    ),
    followUp: { action: "retry", label: "Check again" },
    choice: { controls: "monitoring_only", add: continueMonitoring, edit: continueMonitoring },
  },
  unverified: {
    title: "Monitoring works",
    detail:
      "This printer did not report whether Developer Mode is on, so Prism3D cannot verify that it will accept controls.",
    callout: (
      <p className="bambu-callout">It will be saved for monitoring only unless you confirm Developer Mode yourself.</p>
    ),
    followUp: { action: "manual", label: bambuControlCopy.manualAction },
    choice: { controls: "monitoring_only", add: "Save for monitoring only", edit: continueMonitoring },
  },
};

export function CheckingBambu({ onCancel }: { onCancel: () => void }) {
  return (
    <Panel title="Checking the printer…" detail="Prism3D reads status only and does not send a test command.">
      <div className="bambu-actions">
        <Button type="button" variant="secondary" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </Panel>
  );
}

export function BambuResult({
  mode,
  editing = false,
  busy,
  onCancel,
  onRetry,
  onManual,
  onChoose,
}: {
  mode: DeveloperMode;
  editing?: boolean;
  busy: boolean;
  onCancel: () => void;
  onRetry: () => void;
  onManual: () => void;
  onChoose: (controls: BambuControls) => void;
}) {
  const { title, detail, callout, followUp, choice } = results[mode];
  const handlers = { retry: onRetry, manual: onManual };
  const label = editing ? choice.edit : choice.add;
  return (
    <Panel title={title} detail={detail}>
      {callout}
      <div className="bambu-actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          Cancel
        </Button>
        {followUp && (
          <Button type="button" variant="secondary" disabled={busy} onClick={handlers[followUp.action]}>
            {followUp.label}
          </Button>
        )}
        <Button type="button" disabled={busy} onClick={() => onChoose(choice.controls)}>
          {busy ? "Saving…" : label}
        </Button>
      </div>
    </Panel>
  );
}

export function AllowBambuControls({
  editing = false,
  busy,
  onBack,
  onConfirm,
}: {
  editing?: boolean;
  busy: boolean;
  onBack: () => void;
  onConfirm: () => void;
}) {
  const checkbox = useRef<HTMLInputElement>(null);
  const [checked, setChecked] = useState(false);
  useEffect(() => checkbox.current?.focus(), []);
  return (
    <Panel
      title="Allow controls?"
      detail="Prism3D could not verify Developer Mode on this printer. Controls are sent only when you use them."
      focusHeading={false}
    >
      <p className="bambu-callout">
        Prism3D does not change these settings and does not send a test command. If Developer Mode is off, controls will
        fail.
      </p>
      <label className="bambu-confirm">
        <input
          ref={checkbox}
          type="checkbox"
          checked={checked}
          disabled={busy}
          onChange={(event) => setChecked(event.currentTarget.checked)}
        />
        I checked on the printer itself that LAN Only and Developer Mode are both on.
      </label>
      <div className="bambu-actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={onBack}>
          Back
        </Button>
        <Button type="button" disabled={!checked || busy} onClick={onConfirm}>
          {busy ? "Saving…" : editing ? "Allow controls" : "Save and allow controls"}
        </Button>
      </div>
    </Panel>
  );
}

function Panel({
  title,
  detail,
  focusHeading = true,
  children,
}: {
  title: string;
  detail: string;
  focusHeading?: boolean;
  children: ReactNode;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (focusHeading) heading.current?.focus();
  }, [focusHeading, title]);
  return (
    <>
      <PageHeader title="Printers" detail="A live view of the machines in your workshop." />
      <section className="bambu-panel">
        <h2 ref={heading} tabIndex={-1}>
          {title}
        </h2>
        <p className="quiet">{detail}</p>
        {children}
      </section>
    </>
  );
}
