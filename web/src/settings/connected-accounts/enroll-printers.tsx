import { useState } from "react";
import { Button, Field } from "../../ui";
import { locationMaxLength } from "../../workshop/data/requests";
import { type Checks, type Connection, type Enrollment, type Passed, printerKey } from "./api";
import { printerCount, Step } from "./printer-step";
import type { Prusa } from "./use-prusa";

type Props = { state: Prusa; account: Connection; passed: Passed[]; checks: Checks; back: () => void };

function draft({ id, organization_id, name, proof }: Passed): Enrollment {
  return { id, organization_id, name, proof, location: null };
}

export function EnrollPrinters({ state, account, passed, checks, back }: Props) {
  const [drafts, setDrafts] = useState(() => passed.map(draft));
  const [confirming, setConfirming] = useState(false);
  const invalid = drafts.some(({ name }) => !name.trim());
  function update(index: number, edit: Partial<Pick<Enrollment, "name" | "location">>) {
    setDrafts(drafts.map((printer, i) => (i === index ? { ...printer, ...edit } : printer)));
  }
  if (confirming) {
    const printers = drafts.map((item) => ({
      ...item,
      name: item.name.trim(),
      location: item.location?.trim() || null,
    }));
    return (
      <Confirmation
        state={state}
        account={account}
        printers={printers}
        checks={checks}
        back={() => setConfirming(false)}
      />
    );
  }
  return (
    <form
      className="prusa-flow"
      onSubmit={(event) => {
        event.preventDefault();
        if (!invalid) setConfirming(true);
      }}
    >
      <Step>Choose names and locations for {printerCount(passed.length)}.</Step>
      {drafts.map((item, index) => (
        <fieldset key={printerKey(item)} className="prusa-flow">
          <legend>
            {passed[index].name}
            {item.organization_id && ` · Organization · ${item.organization_id}`}
          </legend>
          <Field
            label="Printer name"
            value={item.name}
            onChange={(event) => update(index, { name: event.target.value })}
            maxLength={256}
            required
          />
          <Field
            label="Location (optional)"
            value={item.location ?? ""}
            onChange={(event) => update(index, { location: event.target.value })}
            maxLength={locationMaxLength}
          />
        </fieldset>
      ))}
      <div className="prusa-actions">
        <Button type="button" variant="secondary" onClick={back}>
          Back
        </Button>
        <Button type="submit" disabled={invalid}>
          Review
        </Button>
      </div>
    </form>
  );
}

type ConfirmationProps = Omit<Props, "passed"> & { printers: Enrollment[] };

function Confirmation({ state, account, printers, checks, back }: ConfirmationProps) {
  const count = printerCount(printers.length);
  const skipped = Array.from(checks).filter(([, { status }]) => status !== "passed");
  const add = () => state.start({ action: "enroll", account, printers });
  return (
    <div className="prusa-flow">
      <Step key={state.added ? "done" : "confirm"}>
        {state.added ? `${count} added for your profile.` : `Add ${count} to your Printers page?`}
      </Step>
      {printers.map((item) => (
        <div className="prusa-row" key={printerKey(item)}>
          <span>
            {item.name}
            <small>
              {item.location ?? "No location"} · Through {account.name}
              {item.organization_id && ` · Organization · ${item.organization_id}`}
            </small>
          </span>
        </div>
      ))}
      {skipped.length > 0 && <strong>Not added</strong>}
      {skipped.map(([printer, { status }]) => (
        <div className="prusa-row" key={printerKey(printer)}>
          <span>
            {printer.name}
            <small>{status === "already_added" ? "Already added" : "Check failed"}</small>
          </span>
        </div>
      ))}
      {state.added ? (
        <div className="prusa-actions">
          <a href="/">Done</a>
        </div>
      ) : (
        <>
          <p>Only you see these printers through your connection. No other printers on {account.name} will be added.</p>
          <div className="prusa-actions">
            <Button type="button" variant="secondary" disabled={!!state.busy} onClick={back}>
              Back
            </Button>
            <Button type="button" disabled={!!state.busy} onClick={add}>
              {state.busy ? "Adding…" : `Add ${count}`}
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
