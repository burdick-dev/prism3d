import { useState } from "react";
import { Banner } from "../../ui";
import { type Session, useDryerChange } from "../data/automatic-drying";
import { dayAndTime, measured, span } from "../data/drying";
import { changeBoundary, correction, type Draft } from "../data/session-times";
import { usePlaces } from "../data/use-places";
import { SpoolDialog } from "../spool-page/dialog";
import { Participation, SessionTime } from "./participation";

type Props = {
  code: string;
  name: string;
  session: Session;
  failed: boolean;
  close: () => void;
};

/** Keep the exact snapshot (including revision) the person chose, independent of live readings. */
export function ReviewSession({ code, name, session, failed, close }: Props) {
  const [draft, setDraft] = useState<Draft>(session);
  const [editing, setEditing] = useState(session.status === "recorded");
  const [discard, setDiscard] = useState(false);
  const [invalid, setInvalid] = useState("");
  const change = useDryerChange(code, close);
  const blocked = failed || change.blocked;
  const interrupted = session.reason === "interrupted";
  const save = () => {
    const result = correction(draft);
    if (typeof result === "string") return setInvalid(result);
    setInvalid("");
    change.save({ session, correction: result });
  };
  const error = failed ? "Session details may be out of date. Close and reopen to try again." : invalid || change.error;
  if (discard) {
    return <Discard {...{ name, session, change, error, blocked }} cancel={() => setDiscard(false)} />;
  }
  return (
    <SpoolDialog
      title={editing ? "Correct session" : "Review drying session"}
      detail={`${name} · Detected automatically`}
      className="automatic"
      onClose={change.close}
    >
      {editing ? (
        <Editor {...{ name, session, draft, setDraft }} busy={change.busy} />
      ) : (
        <Review {...{ session, draft, setDraft }} edit={() => setEditing(true)} />
      )}
      {error && <Banner>{error}</Banner>}
      <div className="spool-actions">
        <button type="button" className="pill secondary" disabled={change.busy} onClick={change.close}>
          {editing ? "Cancel" : "Decide later"}
        </button>
        <ReviewAction {...{ editing, interrupted, blocked, save }} edit={() => setEditing(true)} />
      </div>
      <button
        type="button"
        className="text-link"
        disabled={blocked}
        onClick={() => {
          setInvalid("");
          setDiscard(true);
        }}
      >
        Discard session
      </button>
    </SpoolDialog>
  );
}

type ActionProps = {
  editing: boolean;
  interrupted: boolean;
  blocked?: boolean;
  save: () => void;
  edit: () => void;
};

function ReviewAction({ editing, interrupted, blocked, save, edit }: ActionProps) {
  return editing || interrupted ? (
    <button type="button" className="pill primary" disabled={blocked} onClick={save}>
      {editing ? "Save changes" : "Save session"}
    </button>
  ) : (
    <button type="button" className="pill primary" onClick={edit}>
      Add spools
    </button>
  );
}

type DiscardProps = Pick<Props, "name" | "session"> & {
  change: ReturnType<typeof useDryerChange>;
  error?: string;
  blocked?: boolean;
  cancel: () => void;
};

function Discard({ name, session, change, error, blocked, cancel }: DiscardProps) {
  return (
    <SpoolDialog
      title="Discard session?"
      detail={`${name} · ${dayAndTime(session.started_at)}`}
      className="automatic"
      onClose={change.close}
    >
      <p>This removes the session and its entries from spool history. It does not move spools or operate the dryer.</p>
      {error && <Banner>{error}</Banner>}
      <div className="spool-actions">
        <button type="button" className="pill secondary" disabled={change.busy} onClick={cancel}>
          Cancel
        </button>
        <button
          type="button"
          className="pill secondary danger"
          disabled={blocked}
          onClick={() => change.save({ session, correction: null })}
        >
          Discard session
        </button>
      </div>
    </SpoolDialog>
  );
}

type Fields = { session: Session; draft: Draft; setDraft: (draft: Draft) => void };

function Review({ session, draft, setDraft, edit }: Fields & { edit: () => void }) {
  return (
    <>
      <div className="session-fact">
        <small>Started</small>
        {dayAndTime(session.started_at)} · detected from power
      </div>
      {session.ended_at ? (
        <>
          <div className="session-fact">
            <small>Finished</small>
            {dayAndTime(session.ended_at)}
          </div>
          <div className="session-fact">
            <small>Measured</small>
            {measured(session.peak_watts, session.energy_kwh)}
          </div>
          <p>No spool was assigned. Add the spools that were inside, or discard the session if the dryer ran empty.</p>
        </>
      ) : (
        <>
          <div className="session-fact">
            <small>Last reading</small>
            {dayAndTime(session.last_reading)}
          </div>
          <div className="spool-form">
            <SessionTime
              label="Finished"
              value={draft.ended_at}
              change={(value) => setDraft(changeBoundary(draft, "ended_at", value))}
            />
          </div>
          <div className="session-fact">
            <small>Spools</small>
            {draft.spools.map(({ code }) => code).join(", ") || "None assigned"}
          </div>
          <p>
            Power readings became unavailable. Enter when the dryer stopped, or discard the session. A new session is
            detected only after the dryer is confirmed at standby.
          </p>
          <button type="button" className="text-link" onClick={edit}>
            Edit times and spools
          </button>
        </>
      )}
    </>
  );
}

function Editor({ name, session, draft, setDraft, busy }: Fields & { name: string; busy: boolean }) {
  const { value, error } = usePlaces();
  return (
    <>
      <div className="spool-form session-times">
        <SessionTime
          label="Started"
          value={draft.started_at}
          change={(value) => setDraft(changeBoundary(draft, "started_at", value))}
        />
        <SessionTime
          label="Finished"
          value={draft.ended_at}
          change={(value) => setDraft(changeBoundary(draft, "ended_at", value))}
        />
      </div>
      {error && <Banner>Spools could not be read. Reopen to add a spool.</Banner>}
      <Participation
        name={name}
        places={error ? null : value}
        draft={draft}
        update={(spools) => setDraft({ ...draft, spools })}
        disabled={busy}
      />
      <p>Each spool keeps only its own time in the dryer. The detected times and measurements stay in history.</p>
      <div className="session-fact">
        <small>Detected</small>
        {session.detected_end
          ? span(session.detected_start, session.detected_end)
          : `${dayAndTime(session.detected_start)} · finish unknown`}
        <span>{measured(session.peak_watts, session.energy_kwh)}</span>
      </div>
    </>
  );
}
