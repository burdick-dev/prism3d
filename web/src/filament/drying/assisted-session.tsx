import { useState } from "react";
import { useAccess } from "../../access";
import { Banner } from "../../ui";
import { peakText, targetText, useProgress } from "../data/assisted";
import { type Session, useDryerChange } from "../data/automatic-drying";
import { dayAndTime, elapsed, measured } from "../data/drying";
import { SpoolDialog } from "../spool-page/dialog";
import { SessionTime } from "./participation";

type Props = {
  code: string;
  name: string;
  session: Session;
  failed: boolean;
  close: () => void;
  correct: () => void;
};

export function AssistedSummary({ session }: { session: Session }) {
  const { actual, remaining } = useProgress(session);
  return remaining > 0 ? (
    <span>
      Drying now · {actual} elapsed · {elapsed(remaining)} remaining · target {session.target_temperature_celsius} °C
    </span>
  ) : (
    <span>Target duration reached · {actual} · still in progress. The dryer may still be running.</span>
  );
}

export function PlanFacts({ session }: { session: Session }) {
  const readings = measured(session.peak_watts, session.energy_kwh);
  return (
    <>
      <div className="session-fact">
        <small>Target</small>
        {targetText(session)}
      </div>
      {session.peak_temperature_celsius !== null && (
        <div className="session-fact">
          <small>Session peak temperature</small>
          {peakText(session.peak_temperature_celsius)}
        </div>
      )}
      {session.watts !== null && (
        <div className="session-fact">
          <small>Power now</small>
          {session.watts} W
        </div>
      )}
      {readings && (
        <div className="session-fact">
          <small>Measured power and energy</small>
          {readings}
        </div>
      )}
      {!readings && session.peak_temperature_celsius === null && <p>No measurements reported.</p>}
    </>
  );
}

function Progress({ session }: { session: Session }) {
  const { actual, remaining } = useProgress(session);
  if (session.ended_at) {
    return (
      <div className="session-fact">
        <small>Actual duration</small>
        {actual}
        {session.detected_end && (
          <span>Power stayed at standby from {dayAndTime(session.detected_end)}. Recorded once.</span>
        )}
      </div>
    );
  }
  return (
    <>
      <div className="session-fact">
        <small>Elapsed</small>
        {actual}
      </div>
      {remaining > 0 ? (
        <div className="session-fact">
          <small>Remaining</small>
          {elapsed(remaining)}
        </div>
      ) : (
        <div className="session-fact" role="status">
          <small>Target duration reached</small>
          {remaining < 0 && `${elapsed(-remaining)} past the target duration. `}
          This is a reminder only. The dryer may still be running.
        </div>
      )}
      {session.power_interrupted && (
        <Banner>
          Power readings became unavailable. Missing readings are not zero. The timer continues. Finish the session when
          you stop the dryer.
        </Banner>
      )}
    </>
  );
}

/** If the worker observes sustained standby while this is open, replace
 * even an open confirmation with the completed record. */
export function AssistedSession(props: Props) {
  const { name, session, failed, close, correct } = props;
  const [confirm, setConfirm] = useState(false);
  const guest = useAccess().role === "guest";
  const active = session.status === "active";
  if (active && confirm && !guest) return <Finish {...props} cancel={() => setConfirm(false)} />;
  return (
    <SpoolDialog title="Drying session" detail={`${name} · Assisted`} className="automatic" onClose={close}>
      <div className="session-fact">
        <small>Started</small>
        {dayAndTime(session.started_at)}
      </div>
      <Progress session={session} />
      <PlanFacts session={session} />
      <div className="session-fact">
        <small>Spools</small>
        {session.spools.map((v) => v.code).join(", ")}
      </div>
      <p>{guest && "View only. "}Filament does not control the dryer.</p>
      <div className="spool-actions">
        <button type="button" className="pill secondary" onClick={close}>
          Close
        </button>
        {!guest && (
          <button
            type="button"
            className="pill primary"
            disabled={failed}
            onClick={active ? () => setConfirm(true) : correct}
          >
            {active ? "Finish session" : "Correct session"}
          </button>
        )}
      </div>
    </SpoolDialog>
  );
}

function Finish({ name, code, session, close, cancel, failed }: Props & { cancel: () => void }) {
  const [finished, setFinished] = useState(() => new Date().toISOString());
  const [error, setError] = useState("");
  const change = useDryerChange(code, close);
  const seconds = (Date.parse(finished) - Date.parse(session.started_at)) / 1000;
  const submit = () => {
    if (!(seconds > 0) || Date.parse(finished) > Date.now()) {
      return setError("Choose a finish after the start and not in the future.");
    }
    setError("");
    change.save({ finish: session, finished_at: finished });
  };
  return (
    <SpoolDialog title="Finish this session?" detail={name} className="automatic" onClose={change.close}>
      <div className="spool-form">
        <SessionTime label="Finished" value={finished} change={setFinished} />
      </div>
      <div className="session-fact">
        <small>Actual duration</small>
        {seconds > 0 ? elapsed(seconds) : "—"}
      </div>
      <p>
        Target: {targetText(session)}. Finishing early or late changes the actual duration, not the plan. Nothing is
        sent to the dryer.
      </p>
      {(error || change.error) && <Banner code={error ? "finish" : change.code}>{error || change.error}</Banner>}
      <div className="spool-actions">
        <button type="button" className="pill secondary" disabled={change.busy} onClick={cancel}>
          Cancel
        </button>
        <button type="button" className="pill primary" disabled={failed || change.blocked} onClick={submit}>
          Finish session
        </button>
      </div>
    </SpoolDialog>
  );
}
