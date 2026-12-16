import { useEffect, useMemo, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import {
  lastPasskey,
  lastProfile,
  type NewInvite,
  type People as PeopleList,
  type Person,
  type ShownCode,
  signInFirst,
  stillOpen,
  without,
} from "./people";
import "./people.css";
import { invite, load, makeCode, remove, rename, type Screen } from "./requests";
import { CreatedCode, type Handlers, MadeCode, Rows } from "./rows";

/** A profile or passkey waiting for the remover to confirm. */
type Removal = { title: string; body: string; path: string; last: string };

export function People() {
  const [list, setList] = useState<PeopleList | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [created, setCreated] = useState<NewInvite | null>(null);
  const [code, setCode] = useState<ShownCode | null>(null);
  const [removing, setRemoving] = useState<Removal | null>(null);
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
      setCode,
      forget: (id) => {
        setList((shown) => shown && without(shown, id));
        setCreated((shown) => (shown?.id === id ? null : shown));
        setCode((shown) => (shown?.for === id ? null : shown));
      },
    }),
    [],
  );

  useEffect(() => {
    void load(screen);
  }, [screen]);

  /** One write at a time; the controls that start one are disabled while it runs. */
  async function write<T>(work: () => Promise<T>): Promise<T | undefined> {
    if (busy) return undefined;
    setBusy(true);
    setNotice(null);
    try {
      return await work();
    } finally {
      setBusy(false);
    }
  }

  const handlers: Handlers = {
    onRemove: (person) => setRemoving(profileRemoval(person)),
    onWithdraw: (id) => void write(() => remove(`/api/people/invites/${id}`, screen)),
    onCode: (person) => void write(() => makeCode(person.id === list?.you ? "you" : person.id, screen)),
    onRename: async (id, label) => Boolean(await write(() => rename(id, label, screen))),
    onRemovePasskey: (person, id) => setRemoving(passkeyRemoval(person, id)),
  };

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
      {list ? <Rows list={list} busy={busy} signedIn={signedIn} handlers={handlers} /> : null}
      {code ? <MadeCode shown={code} name={list?.people.find((person) => person.id === code.for)?.name ?? ""} /> : null}
      {created ? <CreatedCode created={created} /> : null}
      {list ? <Invite signedIn={signedIn} busy={busy} onInvite={() => void write(() => invite(screen))} /> : null}
      {removing ? (
        <ConfirmDialog
          title={removing.title}
          confirm="Remove"
          busyConfirm="Removing…"
          notice={notice}
          busy={busy}
          onConfirm={() =>
            void write(async () => {
              if (await remove(removing.path, screen, removing.last)) setRemoving(null);
            })
          }
          onCancel={() => {
            if (busy) return;
            setRemoving(null);
            setNotice(null);
          }}
        >
          {removing.body}
        </ConfirmDialog>
      ) : null}
    </section>
  );
}

function profileRemoval(person: Person): Removal {
  return {
    title: `Remove ${person.name}?`,
    body: `${person.name} is signed out at once, and can come back only with a new invite code.`,
    path: `/api/people/${person.id}`,
    last: lastProfile,
  };
}

function passkeyRemoval(person: Person, id: string): Removal {
  const label = person.passkeys.find((passkey) => passkey.id === id)?.label ?? "this passkey";
  return {
    title: `Remove ${label}?`,
    body: `It stops signing in to ${person.name}'s profile at once, and anyone signed in with it is signed out. Their other passkeys still work.`,
    path: `/api/people/passkeys/${id}`,
    last: lastPasskey,
  };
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

function Banners({ messages }: { messages: (string | null)[] }) {
  return messages.map((message) => (message ? <Banner key={message}>{message}</Banner> : null));
}
