import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { choices } from "../data/assignment";
import type { Visit } from "../data/automatic-drying";
import { dayAndTime, localInput, span } from "../data/drying";
import type { Places } from "../data/places";
import { type Draft, problemText, type TimeProblem, visitError, whole } from "../data/session-times";
import { listedText } from "../data/spool-names";
import { SpoolSearch } from "../places/assign-spool";
import { SpoolDialog } from "../spool-page/dialog";

type Field = { label: string; value: string | null; change: (value: string) => void };

/** Change only the field the person edited. Other instants retain the exact offset and precision received. */
export function SessionTime({ label, value, change }: Field) {
  return (
    <label>
      <span>{label}</span>
      <input
        type="datetime-local"
        step="1"
        value={value ? localInput(value, true) : ""}
        onChange={(event) => {
          const local = event.currentTarget.value;
          change(local ? new Date(local).toISOString() : "");
        }}
      />
    </label>
  );
}

type Props = {
  name: string;
  places: Places | null;
  draft: Draft;
  update: (spools: Visit[]) => void;
  disabled: boolean;
};

type Selection = { index: number; visit: Visit };

function visitSummary(visit: Visit, draft: Draft) {
  const part = whole(visit, draft) ? "Whole session" : "Part of the session";
  const times = visit.ended_at && visit.started_at ? span(visit.started_at, visit.ended_at) : "Finish unknown";
  return `${part} · ${times} ›`;
}

export function Participation({ name, places, draft, update, disabled }: Props) {
  const [picking, setPicking] = useState(false);
  const [selected, select] = useState<Selection | null>(null);
  const [query, setQuery] = useState("");
  const all = places && choices(places, null, "");
  const label = (code: string) => {
    const chip = all?.find((item) => item.chip.code === code)?.chip;
    return chip ? listedText(chip.color?.name, code) : code;
  };
  return (
    <>
      {draft.spools.map((visit, index) => (
        <button
          key={`${visit.code}/${visit.started_at}`}
          type="button"
          className="session-fact"
          disabled={disabled}
          onClick={() => select({ index, visit })}
        >
          <small>{label(visit.code)}</small>
          {visitSummary(visit, draft)}
        </button>
      ))}
      <button
        type="button"
        className="pill secondary"
        disabled={!places || disabled}
        onClick={() => {
          setQuery("");
          setPicking(true);
        }}
      >
        Add a spool
      </button>
      {picking && places && (
        <SpoolSearch
          title="Add a spool to this session"
          detail={`Choose a spool that was in ${name}. Its time is set on the next step. The spool is not moved.`}
          {...{ query, setQuery }}
          shown={choices(places, null, query)}
          choose={({ chip }) => {
            setPicking(false);
            select({
              index: draft.spools.length,
              visit: { code: chip.code, started_at: draft.started_at, ended_at: draft.ended_at },
            });
          }}
          close={() => setPicking(false)}
        />
      )}
      {selected && (
        <Interval
          {...selected}
          title={label(selected.visit.code)}
          draft={draft}
          close={() => select(null)}
          done={(spools) => {
            update(spools);
            select(null);
          }}
        />
      )}
    </>
  );
}

type IntervalProps = Selection & { title: string; draft: Draft; close: () => void; done: (spools: Visit[]) => void };

function Interval({ title, draft, index, visit, close, done }: IntervalProps) {
  const [item, setItem] = useState(visit);
  const [error, setError] = useState<TimeProblem | null>(null);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const invalid = visitError(draft, item, index);
    if (invalid) return setError(invalid);
    const spools = [...draft.spools];
    spools[index] = item;
    done(spools);
  };
  return (
    <SpoolDialog title={title} detail="Time in the dryer during this session" className="automatic" onClose={close}>
      <form className="spool-form" onSubmit={submit} noValidate>
        <SessionTime
          label="In from"
          value={item.started_at}
          change={(started_at) => setItem({ ...item, started_at })}
        />
        <SessionTime label="Out at" value={item.ended_at} change={(ended_at) => setItem({ ...item, ended_at })} />
        {draft.started_at && draft.ended_at && (
          <p>
            Must fall inside the session, {dayAndTime(draft.started_at)} to {dayAndTime(draft.ended_at)}.
          </p>
        )}
        {error && <Banner code={error}>{problemText(error)}</Banner>}
        <div className="spool-actions">
          <button type="button" className="pill secondary" onClick={close}>
            Cancel
          </button>
          <button type="submit" className="pill primary">
            Save
          </button>
        </div>
        {index < draft.spools.length && (
          <button type="button" className="text-link" onClick={() => done(draft.spools.filter((_, i) => i !== index))}>
            Remove from session
          </button>
        )}
      </form>
    </SpoolDialog>
  );
}
