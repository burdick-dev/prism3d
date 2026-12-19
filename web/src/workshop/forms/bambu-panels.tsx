import "./forms.css";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Button, PageHeader } from "../../ui";
import type { BambuControls, DeveloperMode } from "../data/printers";

const results = {
  on: {
    title: "Developer Mode is on",
    detail: "Prism3D can monitor and control this printer.",
  },
  off: {
    title: "Developer Mode is off",
    detail: "Prism3D can monitor this printer, but the printer will not accept controls.",
  },
  unverified: {
    title: "Monitoring works",
    detail:
      "This printer did not report whether Developer Mode is on, so Prism3D cannot verify that it will accept controls.",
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
  return (
    <Panel {...results[mode]}>
      {mode === "off" && (
        <p className="bambu-callout off">
          To use controls, turn on LAN Only and Developer Mode on the printer, then check again. Prism3D never changes
          these settings.
        </p>
      )}
      {mode === "unverified" && (
        <p className="bambu-callout">
          It will be saved for monitoring only unless you confirm Developer Mode yourself.
        </p>
      )}
      <div className="bambu-actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          Cancel
        </Button>
        {mode === "off" && (
          <Button type="button" variant="secondary" disabled={busy} onClick={onRetry}>
            Check again
          </Button>
        )}
        {mode === "unverified" && (
          <Button type="button" variant="secondary" disabled={busy} onClick={onManual}>
            I checked Developer Mode
          </Button>
        )}
        <Button type="button" disabled={busy} onClick={() => onChoose(mode === "on" ? "verified" : "monitoring_only")}>
          {busy ? "Saving…" : primaryLabel(mode, editing)}
        </Button>
      </div>
    </Panel>
  );
}

function primaryLabel(mode: DeveloperMode, editing: boolean) {
  if (mode === "on") return editing ? "Use verified controls" : "Save printer";
  return mode === "off" || editing ? "Continue monitoring only" : "Save for monitoring only";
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
