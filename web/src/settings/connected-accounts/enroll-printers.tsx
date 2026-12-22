import { useState } from "react";
import { Button, Field } from "../../ui";
import { locationMaxLength } from "../../workshop/data/requests";
import { type Connection, type Enrollment, type Passed, printerKey } from "./api";
import { printerCount, type Reviewed, Step } from "./printer-step";
import type { Prusa } from "./use-prusa";

type Props = { state: Prusa; account: Connection; passed: Passed[]; reviewed: Reviewed; back: () => void };

function draft({ id, organization_id, name, proof, local }: Passed): Enrollment {
  return { id, organization_id, name, proof, location: null, ...(local && { local_id: local.id }) };
}

function LinkTarget({ local }: { local: Passed["local"] }) {
  return local ? <strong>Link to {local.name}</strong> : null;
}

export function EnrollPrinters(props: Props) {
  const { passed, back } = props;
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
    return <Confirmation {...props} printers={printers} back={() => setConfirming(false)} />;
  }
  return (
    <form
      className="prusa-flow"
      onSubmit={(event) => {
        event.preventDefault();
        if (!invalid) setConfirming(true);
      }}
    >
      <Step>Choose private names and locations for {printerCount(passed.length)}.</Step>
      {drafts.map((item, index) => (
        <fieldset key={printerKey(item)} className="prusa-flow">
          <legend>
            {passed[index]?.name}
            {item.organization_id && ` · Organization · ${item.organization_id}`}
          </legend>
          <LinkTarget local={passed[index]?.local} />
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

type ConfirmationProps = Props & { printers: Enrollment[] };

function confirmation(passed: Passed[]) {
  const links = passed.flatMap(({ local }) => (local ? [local.name] : []));
  const count = printerCount(passed.length);
  if (!links.length) {
    return {
      prompt: `Add ${count} to your Printers page?`,
      action: `Add ${count}`,
      pending: "Adding…",
      done: `${count} added for your profile.`,
    };
  }
  const standalone = passed.length - links.length;
  const action = standalone
    ? `Add ${printerCount(standalone)} and link ${printerCount(links.length)}`
    : links.length === 1
      ? `Link to ${links[0]}`
      : `Link ${count}`;
  return { prompt: `${action}?`, action, pending: "Linking…", done: "Prusa Connect changes saved for your profile." };
}

function skippedReason(status: string) {
  if (status === "already_added") return "Already added";
  return status === "not_matched" ? "Not a match" : "Check failed";
}

type Row = { item: Enrollment; local: Passed["local"]; account: Connection; added?: boolean | undefined };

function EnrollmentRow({ item, local, account, added }: Row) {
  return (
    <div className="prusa-row">
      <span>
        {item.name}
        {local && (
          <small>
            {added ? "Linked to" : "Link to"} {local.name}
          </small>
        )}
        <small>
          {item.location ?? "No location"} · Through {account.name}
          {item.organization_id && ` · Organization · ${item.organization_id}`}
        </small>
      </span>
    </div>
  );
}

function Confirmation({ state, account, passed, printers, reviewed, back }: ConfirmationProps) {
  const { prompt, action, pending, done } = confirmation(passed);
  const skipped = Array.from(reviewed).filter(([, { status }]) => status !== "passed");
  const add = () => state.start({ action: "enroll", account, printers });
  return (
    <div className="prusa-flow">
      <Step key={state.added ? "done" : "confirm"}>{state.added ? done : prompt}</Step>
      {printers.map((item, index) => (
        <EnrollmentRow
          key={printerKey(item)}
          item={item}
          local={passed[index]?.local}
          account={account}
          added={state.added}
        />
      ))}
      {skipped.length > 0 && <strong>Not added</strong>}
      {skipped.map(([printer, { status }]) => (
        <div className="prusa-row" key={printerKey(printer)}>
          <span>
            {printer.name}
            <small>{skippedReason(status)}</small>
          </span>
        </div>
      ))}
      {state.added ? (
        <div className="prusa-actions">
          <a href="/">Done</a>
        </div>
      ) : (
        <>
          {passed.some(({ local }) => local) ? (
            <p>
              Each linked printer keeps one card. The existing workshop setup stays unchanged. Your Prusa account and
              Connect camera stay private. Linking creates no new history.
            </p>
          ) : (
            <p>
              Only you see these printers through your connection. No other printers on {account.name} will be added.
            </p>
          )}
          <div className="prusa-actions">
            <Button type="button" variant="secondary" disabled={!!state.busy} onClick={back}>
              Back
            </Button>
            <Button type="button" disabled={!!state.busy} onClick={add}>
              {state.busy ? pending : action}
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
