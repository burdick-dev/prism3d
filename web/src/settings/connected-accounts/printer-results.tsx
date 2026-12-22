import { useState } from "react";
import { Button } from "../../ui";
import { type Connection, type Discovery, type LocalTarget, type Printer, printerKey } from "./api";
import { EnrollPrinters } from "./enroll-printers";
import { printerCount, reviewChecks, Step } from "./printer-step";
import type { Prusa } from "./use-prusa";
import "./printers.css";

type Summary = { result: Discovery; dismiss: () => void; review: () => void };

export function DiscoverySummary({ result, dismiss, review }: Summary) {
  const count = result.printers.length;
  return (
    <>
      <p role="status">
        <strong>{count ? `${printerCount(count)} found` : "No printers found"}</strong>
        {result.truncated && " · Partial list. Prusa returned more results than Prism3D can show."}
      </p>
      <p>Nothing has been added. You can check for new printers later.</p>
      <div className="discover-settings-actions">
        {count > 0 && (
          <Button type="button" variant="secondary" onClick={review}>
            Review printers
          </Button>
        )}
        <Button type="button" variant="secondary" onClick={dismiss}>
          Not now
        </Button>
      </div>
    </>
  );
}

type Review = {
  account: Connection;
  state: Prusa;
  result: Discovery;
  onCancel: () => void;
  localTarget?: LocalTarget | undefined;
};

export function PrinterReview(props: Review) {
  const { state, account, result, onCancel, localTarget } = props;
  const [selected, setSelected] = useState(new Set<Printer>());
  if (state.checks) return <TestedPrinters {...props} {...reviewChecks(state.checks, localTarget)} />;
  const available = result.printers.filter((printer) => !printer.already_added);
  const chosen = available.filter((printer) => selected.has(printer));
  const toggle = (printer: Printer) => {
    const next = new Set(selected);
    if (next.has(printer)) next.delete(printer);
    else next.add(printer);
    setSelected(next);
  };
  return (
    <div className="prusa-flow">
      <Step>
        {printerCount(result.printers.length)} found on {account.name}.{" "}
        {localTarget
          ? `Choose printers to test. Only a verified match for ${localTarget.name} can be linked.`
          : "Choose the ones to add."}{" "}
        Nothing changes until you confirm.{" "}
        {result.truncated && "Partial list. Prusa returned more results than Prism3D can show."}
      </Step>
      <div className="prusa-row">
        <span>
          Your connection<small>{account.name} · No extra key needed</small>
        </span>
      </div>
      <PrinterGroups printers={result.printers} selected={selected} toggle={toggle} busy={!!state.busy} />
      <div className="prusa-actions">
        <Button type="button" variant="secondary" disabled={!!state.busy} onClick={onCancel}>
          {state.destination === "general" ? "Not now" : "Cancel"}
        </Button>
        <Button
          type="button"
          variant="secondary"
          disabled={!!state.busy || !available.length}
          onClick={() => setSelected(new Set(available))}
        >
          Select all available
        </Button>
        <Button
          type="button"
          disabled={!!state.busy || !chosen.length}
          onClick={() => state.start({ action: "test-printers", account, printers: chosen })}
        >
          {state.busy ? "Testing…" : "Test selected"}
        </Button>
      </div>
    </div>
  );
}

type Groups = { printers: Printer[]; selected: Set<Printer>; toggle: (printer: Printer) => void; busy: boolean };

function PrinterGroups({ printers, selected, toggle, busy }: Groups) {
  const groups = new Map<string | null, Printer[]>();
  for (const printer of printers) {
    const id = printer.organization_id;
    const group = groups.get(id) ?? [];
    group.push(printer);
    groups.set(id, group);
  }
  return Array.from(groups, ([id, group]) => {
    const label = id === null ? "Personal" : `Organization · ${id}`;
    return (
      <div className="prusa-flow" key={label}>
        <strong>{label}</strong>
        <ul className="prusa-printers" aria-label={label}>
          {group.map((printer) => (
            <li key={printer.id}>
              {printer.already_added ? (
                <div className="prusa-row">
                  <span>
                    {printer.name}
                    <small>Already added</small>
                  </span>
                </div>
              ) : (
                <label className="prusa-row">
                  <input
                    type="checkbox"
                    disabled={busy}
                    checked={selected.has(printer)}
                    onChange={() => toggle(printer)}
                  />
                  <span>
                    {printer.name}
                    <small>{summary(printer)}</small>
                  </span>
                </label>
              )}
            </li>
          ))}
        </ul>
      </div>
    );
  });
}

function summary({ model, online, state }: Printer) {
  const availability = online === null ? null : online ? "Online" : "Offline";
  return [model, availability, state].filter(Boolean).join(" · ") || "Status unknown";
}

const outcomes = {
  passed: "Passed",
  offline: "Failed · Offline",
  unavailable: "Failed · Unavailable through Prusa Connect",
  already_added: "Already added",
  not_matched: "Not a match",
};

type Tested = Review & ReturnType<typeof reviewChecks>;

function TestSummary({ reviewed, passed, ambiguous, localTarget }: Tested) {
  return (
    <>
      <Step>
        {localTarget
          ? `${passed.length ? "Verified match" : "No match"} for ${localTarget.name}.`
          : `${passed.length} of ${printerCount(reviewed.size)} passed. Only printers that pass can be added.`}
      </Step>
      {Array.from(reviewed, ([printer, check]) => (
        <div className="prusa-row" key={printerKey(printer)}>
          <span>
            {printer.name}
            <small>
              {outcomes[check.status]} ·{" "}
              {printer.organization_id ? `Organization · ${printer.organization_id}` : "Personal"}
            </small>
            {check.status === "passed" && check.local && <strong>Link to {check.local.name}</strong>}
          </span>
        </div>
      ))}
      {ambiguous && <p>Multiple printers match the same shared printer. Go back and test one at a time.</p>}
    </>
  );
}

function TestedPrinters(props: Tested) {
  const [editing, setEditing] = useState(false);
  const canContinue = props.passed.length > 0 && !props.ambiguous;
  if (editing && canContinue) return <EnrollPrinters {...props} back={() => setEditing(false)} />;
  return <TestResults {...props} next={canContinue ? () => setEditing(true) : undefined} />;
}

function TestResults(props: Tested & { next?: (() => void) | undefined }) {
  const { account, state, reviewed, passed, next } = props;
  const failed = Array.from(reviewed).filter(([, { status }]) => status === "offline" || status === "unavailable");
  const retry = () => state.start({ action: "test-printers", account, printers: failed.map(([printer]) => printer) });
  return (
    <div className="prusa-flow">
      <TestSummary {...props} />
      {failed.length > 0 && (
        <p>Check that the printers are on and online in Prusa Connect, then retry. Nothing has been added yet.</p>
      )}
      <div className="prusa-actions">
        <Button type="button" variant="secondary" disabled={!!state.busy} onClick={state.review}>
          Back
        </Button>
        {failed.length > 0 && (
          <Button type="button" variant="secondary" disabled={!!state.busy} onClick={retry}>
            {state.busy ? "Testing…" : `Retry failed check${failed.length === 1 ? "" : "s"}`}
          </Button>
        )}
        {next && (
          <Button type="button" disabled={!!state.busy} onClick={next}>
            Continue with {printerCount(passed.length)}
          </Button>
        )}
      </div>
    </div>
  );
}
