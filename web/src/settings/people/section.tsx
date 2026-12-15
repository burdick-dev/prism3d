import { useEffect, useMemo, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import { type NewInvite, type People as PeopleList, type Person, signInFirst, stillOpen, without } from "./people";
import "./people.css";
import { invite, load, remove as removeAt, type Screen } from "./requests";
import { CreatedCode, Rows } from "./rows";

export function People() {
  const [list, setList] = useState<PeopleList | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [created, setCreated] = useState<NewInvite | null>(null);
  const [removing, setRemoving] = useState<Person | null>(null);
  const [busy, setBusy] = useState(false);
  const signedIn = Boolean(list?.you);

  const screen = useMemo<Screen>(
    () => ({
      show: (body) => {
        setList(body);
        setCreated((shown) => stillOpen(shown, body));
      },
      setError,
      setNotice,
      setCreated,
      forget: (id) => {
        setList((shown) => shown && without(shown, id));
        setCreated((shown) => (shown?.id === id ? null : shown));
      },
    }),
    [],
  );

  useEffect(() => {
    void load(screen);
  }, [screen]);

  /** One write at a time; the controls that start one are disabled while it runs. */
  async function write(work: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      await work();
    } finally {
      setBusy(false);
    }
  }

  const remove = (path: string) => removeAt(path, screen);

  return (
    <section className="people">
      <div className="section-head">
        <h2>People</h2>
        <p>
          Everyone here can run the workshop, invite people and remove anyone. Prism3D keeps only the name each person
          chose.
        </p>
      </div>
      <Banners messages={[error, removing ? null : notice]} />
      {list ? (
        <Rows
          list={list}
          busy={busy}
          signedIn={signedIn}
          onRemove={setRemoving}
          onWithdraw={(id) => void write(async () => void (await remove(`/api/people/invites/${id}`)))}
        />
      ) : null}
      {created ? <CreatedCode created={created} /> : null}
      {list ? <Invite signedIn={signedIn} busy={busy} onInvite={() => void write(() => invite(screen))} /> : null}
      {removing ? (
        <RemoveDialog
          person={removing}
          notice={notice}
          busy={busy}
          onConfirm={() =>
            void write(async () => {
              if (await remove(`/api/people/${removing.id}`)) setRemoving(null);
            })
          }
          onCancel={() => {
            setRemoving(null);
            setNotice(null);
          }}
        />
      ) : null}
    </section>
  );
}

/** The button that makes an invite, or, while sign-in is off, why there is none. */
function Invite({ signedIn, busy, onInvite }: { signedIn: boolean; busy: boolean; onInvite: () => void }) {
  if (!signedIn) return <p className="hint">{signInFirst}</p>;
  return (
    <div className="actions">
      <Button type="button" disabled={busy} onClick={onInvite}>
        Create invite code
      </Button>
    </div>
  );
}

function RemoveDialog({
  person,
  notice,
  busy,
  onConfirm,
  onCancel,
}: {
  person: Person;
  notice: string | null;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <ConfirmDialog
      title={`Remove ${person.name}?`}
      confirm="Remove"
      busyConfirm="Removing…"
      notice={notice}
      busy={busy}
      onConfirm={onConfirm}
      onCancel={() => {
        if (!busy) onCancel();
      }}
    >
      {person.name} is signed out at once, and can come back only with a new invite code.
    </ConfirmDialog>
  );
}

function Banners({ messages }: { messages: (string | null)[] }) {
  return messages.map((message) => (message ? <Banner key={message}>{message}</Banner> : null));
}
