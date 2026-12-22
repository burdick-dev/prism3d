import { useState } from "react";
import { useAccess } from "../../access";
import { Banner } from "../../ui";
import { duration } from "../data/assisted";
import { type Session, useDryer } from "../data/automatic-drying";
import { clock, dayAndTime, energyText, shortDay, span } from "../data/drying";
import { listedText } from "../data/spool-names";
import { usePlaces } from "../data/use-places";
import { SpoolDialog } from "../spool-page/dialog";
import { AssistedSession, AssistedSummary } from "./assisted-session";
import { PlanSession } from "./plan-session";
import { ReviewSession } from "./review-session";
import "./automatic.css";

type Place = { code: string; name: string };

const power = (session: Session) => (session.watts == null ? "Unavailable" : `${session.watts} W`);
const reason = (session: Session) => (session.reason === "interrupted" ? "Finish unknown" : "Unassigned");
const source = (session: Session) => (session.target_seconds ? "assisted" : "detected");

function reviewCount(pending: Session[]) {
  const only = pending.length === 1 ? pending[0] : undefined;
  return only ? `1 session needs review · ${reason(only).toLowerCase()}` : `${pending.length} sessions need review`;
}

type View = Session | "pending";
type Rows = { sessions: Session[]; failed: boolean; choose: (view: View) => void };

export function DryerSessions(place: Place) {
  const { value, failed, retry } = useDryer(place.code);
  const sessions = value?.sessions ?? [];
  const [view, setView] = useState<View | null>(null);
  if (!value && !failed) return null;
  const rows = { sessions, failed, choose: setView };
  return (
    <section className="dryer-sessions" aria-label="Drying sessions">
      {failed && (
        <Banner>
          Drying sessions could not be read. Shown details may be out of date.{" "}
          <button type="button" className="text-link" onClick={retry}>
            Try again
          </button>
        </Banner>
      )}
      <Current key={place.code} {...rows} place={place} />
      <SessionRows {...rows} />
      {view && <SessionDialog {...rows} place={place} view={view} close={() => setView(null)} />}
    </section>
  );
}

function Current({ sessions, failed, choose, place }: Rows & { place: Place }) {
  const guest = useAccess().role === "guest";
  const active = sessions.find((session) => session.status === "active");
  const [plan, setPlan] = useState<{ detected?: Session | undefined } | null>(null);
  const open = () => setPlan({ detected: active });
  return (
    <>
      <div className="dryer-current">
        {active && <Active session={active} open={() => choose(active)} />}
        {!guest && !active?.target_seconds && (
          <button type="button" className="pill secondary" disabled={failed} onClick={open}>
            {active ? "Add a plan" : "Plan a session"}
          </button>
        )}
      </div>
      {plan && !guest && <PlanSession {...place} {...plan} failed={failed} close={() => setPlan(null)} />}
    </>
  );
}

function Active({ session, open }: { session: Session; open: () => void }) {
  return (
    <>
      {session.target_seconds ? (
        <AssistedSummary session={session} />
      ) : (
        <span>
          Drying now · detected {clock(session.started_at)} · {duration(session)} · {power(session)}
        </span>
      )}
      <button type="button" className="text-link" onClick={open}>
        View session
      </button>
      <p>Filament does not control the dryer.</p>
    </>
  );
}

function SessionRows({ sessions, failed, choose }: Rows) {
  const guest = useAccess().role === "guest";
  const pending = sessions.filter((session) => session.status === "review");
  const latest = sessions.find((session) => session.status === "recorded");
  return (
    <>
      {pending.length > 0 && (
        <div>
          <span>{reviewCount(pending)}</span>
          <button
            type="button"
            className="text-link"
            disabled={failed}
            onClick={() => choose((pending.length === 1 && pending[0]) || "pending")}
          >
            {guest ? "View details" : "Review"}
          </button>
        </div>
      )}
      {latest && (
        <div>
          <span>
            Last run {shortDay(latest.started_at)} · {duration(latest)} ·{" "}
            {latest.corrected ? "times corrected" : source(latest)}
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
    const session = sessions.find((item) => item.id === view.id);
    if (session?.target_seconds)
      return <AssistedSession {...place} {...{ session, failed, close }} correct={() => choose(session)} />;
    return <SessionDetails {...place} session={session} close={close} />;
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
            : `${dayAndTime(session.started_at)} · readings unavailable since ${dayAndTime(session.last_reading ?? session.started_at)}`}{" "}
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

type DetailsProps = Place & { session?: Session | undefined; close: () => void };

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
              <small>{reason(session)}</small>Last reading · {dayAndTime(session.last_reading ?? session.started_at)}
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
