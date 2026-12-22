import { useState } from "react";
import { useAccess } from "../../access";
import { Banner } from "../../ui";
import { type Session, useDryer } from "../data/automatic-drying";
import { clock, dayAndTime, elapsed, energyText, shortDay, span } from "../data/drying";
import { listedText } from "../data/spool-names";
import { usePlaces } from "../data/use-places";
import { SpoolDialog } from "../spool-page/dialog";
import { ReviewSession } from "./review-session";
import "./automatic.css";

type Place = { code: string; name: string };

function duration(session: Session) {
  const end = session.ended_at ? Date.parse(session.ended_at) : Date.now();
  return elapsed((end - Date.parse(session.started_at)) / 1000);
}

const power = (session: Session) => (session.watts == null ? "Unavailable" : `${session.watts} W`);
const reason = (session: Session) => (session.reason === "interrupted" ? "Finish unknown" : "Unassigned");

function reviewCount(pending: Session[]) {
  return pending.length === 1
    ? `1 session needs review · ${reason(pending[0]).toLowerCase()}`
    : `${pending.length} sessions need review`;
}

type View = Session | "pending";
type Rows = { sessions: Session[]; failed: boolean; choose: (view: View) => void };

export function DryerSessions(place: Place) {
  const { value, failed, retry } = useDryer(place.code);
  const sessions = value?.sessions ?? [];
  const [view, setView] = useState<View | null>(null);
  if (!failed && !sessions.length && !view) return null;
  const rows = { sessions, failed, choose: setView };
  return (
    <section className="dryer-sessions" aria-label="Automatic drying">
      {failed && (
        <Banner>
          Drying sessions could not be read. Shown details may be out of date.{" "}
          <button type="button" className="text-link" onClick={retry}>
            Try again
          </button>
        </Banner>
      )}
      <SessionRows {...rows} />
      {view && <SessionDialog {...rows} place={place} view={view} close={() => setView(null)} />}
    </section>
  );
}

function SessionRows({ sessions, failed, choose }: Rows) {
  const guest = useAccess().role === "guest";
  const active = sessions.find((session) => session.status === "active");
  const pending = sessions.filter((session) => session.status === "review");
  const latest = sessions.find((session) => session.status === "recorded");
  return (
    <>
      {active && (
        <>
          <p>Detected from power draw. Filament does not control the dryer.</p>
          <div>
            <span>
              Drying now · detected {clock(active.detected_start)} · {duration(active)} · {power(active)}
            </span>
            <button type="button" className="text-link" onClick={() => choose(active)}>
              View session
            </button>
          </div>
        </>
      )}
      {pending.length > 0 && (
        <div>
          <span>{reviewCount(pending)}</span>
          <button
            type="button"
            className="text-link"
            disabled={failed}
            onClick={() => choose(pending.length === 1 ? pending[0] : "pending")}
          >
            {guest ? "View details" : "Review"}
          </button>
        </div>
      )}
      {latest && (
        <div>
          <span>
            Last run {shortDay(latest.started_at)} · {duration(latest)} ·{" "}
            {latest.corrected ? "times corrected" : "detected"}
          </span>
          <button type="button" className="text-link" disabled={failed} onClick={() => choose(latest)}>
            {guest ? "View last run" : "Correct session"}
          </button>
        </div>
      )}
    </>
  );
}

type DialogProps = Rows & { place: Place; view: View; close: () => void };

function SessionDialog({ place, sessions, view, choose, failed, close }: DialogProps) {
  const guest = useAccess().role === "guest";
  if (view === "pending") {
    const pending = sessions.filter((item) => item.status === "review");
    return <Pending name={place.name} sessions={pending} choose={choose} close={close} />;
  }
  if (guest || view.status === "active") {
    return <SessionDetails {...place} session={sessions.find((item) => item.id === view.id)} close={close} />;
  }
  return <ReviewSession {...place} session={view} failed={failed} close={close} />;
}

type PendingProps = { name: string; sessions: Session[]; choose: (session: Session) => void; close: () => void };

function Pending({ name, sessions, choose, close }: PendingProps) {
  return (
    <SpoolDialog
      title="Sessions to review"
      detail={`${name} · ${sessions.length} sessions`}
      onClose={close}
      className="automatic"
    >
      {sessions.map((session) => (
        <button className="session-fact" key={session.id} type="button" onClick={() => choose(session)}>
          <small>{reason(session)}</small>
          {session.ended_at
            ? `${shortDay(session.started_at)} · ${span(session.started_at, session.ended_at)} · ${duration(session)}`
            : `${dayAndTime(session.started_at)} · readings unavailable since ${dayAndTime(session.last_reading)}`}{" "}
          ›
        </button>
      ))}
      <p>Each session is reviewed on its own. A session stays here until it is saved or discarded.</p>
      <button type="button" className="pill secondary" onClick={close}>
        Close
      </button>
    </SpoolDialog>
  );
}

type DetailsProps = Place & { session?: Session; close: () => void };

function SessionDetails({ code, name, session, close }: DetailsProps) {
  const { value } = usePlaces();
  const current = session?.status === "active";
  const spools = value?.places.find((place) => place.code === code)?.spools;
  return (
    <SpoolDialog
      title="Drying session"
      detail={current ? `${name} · In progress` : name}
      onClose={close}
      className="automatic"
    >
      {session ? (
        <>
          <div className="session-fact">
            <small>Started</small>
            {dayAndTime(session.started_at)} · detected from power
          </div>
          {session.reason && (
            <div className="session-fact">
              <small>{reason(session)}</small>Last reading · {dayAndTime(session.last_reading)}
            </div>
          )}
          {session.ended_at && (
            <div className="session-fact">
              <small>Finished</small>
              {dayAndTime(session.ended_at)}
            </div>
          )}
          {session.reason !== "interrupted" && (
            <div className="session-fact">
              <small>Elapsed</small>
              {duration(session)}
            </div>
          )}
          <Measurements session={session} />
          <div className="session-fact">
            <small>Spools</small>
            {session.spools.map((visit) => (
              <span key={`${visit.code}/${visit.started_at}`}>
                {listedText(spools?.find((spool) => spool.code === visit.code)?.color?.name, visit.code)} ·{" "}
                {visit.ended_at ? span(visit.started_at, visit.ended_at) : `since ${clock(visit.started_at)}`}
              </span>
            ))}
            {!session.spools.length && "None assigned"}
          </div>
          <p>Filament does not control the dryer. Temperature and dryness are never inferred from power.</p>
        </>
      ) : (
        <p>This session is no longer available.</p>
      )}
      <button type="button" className="pill secondary" onClick={close}>
        Close
      </button>
    </SpoolDialog>
  );
}

function Measurements({ session }: { session: Session }) {
  const current = session.status === "active";
  return (
    <>
      {current && (
        <div className="session-fact">
          <small>Power now</small>
          {power(session)}
        </div>
      )}
      <div className="session-fact">
        <small>Peak</small>
        {session.peak_watts} W
      </div>
      {session.energy_kwh !== null && (
        <div className="session-fact">
          <small>{current ? "Energy so far" : "Energy"}</small>
          {energyText(session.energy_kwh)}
        </div>
      )}
    </>
  );
}
