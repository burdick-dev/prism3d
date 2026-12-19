import { useEffect, useRef, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import { SettingsHeading } from "../heading";
import { day, lastPasskey, lastProfile, type NewInvite, type Person, signInFirst } from "./people";
import "./people.css";
import { invite, makeCode, remove, rename, type Screen } from "./requests";
import { type Handlers, MadeCode, Rows } from "./rows";
import { usePeopleScreen, useWrite } from "./state";

/** A profile or passkey waiting for the remover to confirm. */
type Removal = { title: string; body: string; path: string; last: string };

type Write = <T>(work: () => Promise<T>) => Promise<T | undefined>;

export function People() {
  const { list, error, notice, setNotice, created, code, screen } = usePeopleScreen();
  const { busy, write } = useWrite(() => setNotice(null));
  const [removing, setRemoving] = useState<Removal | null>(null);
  const signedIn = Boolean(list?.you);
  const handlers = handlersFor(screen, write, list?.you ?? null, setRemoving);
  const codeFor = list?.people.find((person) => person.id === code?.for)?.name ?? "";

  return (
    <section className="settings-card people">
      <SettingsHeading title="People" scope="Workshop">
        Everyone here can run the workshop, invite people and remove anyone. Prism3D keeps only the name each person
        chose.
      </SettingsHeading>
      <Banners messages={[error, removing ? null : notice]} />
      {list ? <Rows list={list} busy={busy} signedIn={signedIn} handlers={handlers} /> : null}
      {code ? <MadeCode shown={code} name={codeFor} /> : null}
      {list ? (
        <Invite signedIn={signedIn} busy={busy} created={created} onInvite={() => void write(() => invite(screen))} />
      ) : null}
      {removing ? (
        <RemoveDialog
          removing={removing}
          notice={notice}
          busy={busy}
          onConfirm={() =>
            void write(async () => {
              if (await remove(removing.path, screen, removing.last)) setRemoving(null);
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

function handlersFor(
  screen: Screen,
  write: Write,
  you: string | null,
  setRemoving: (removal: Removal) => void,
): Handlers {
  return {
    onRemove: (person) => setRemoving(profileRemoval(person)),
    onWithdraw: (id) => void write(() => remove(`/api/people/invites/${id}`, screen)),
    onCode: (person) => void write(() => makeCode(person.id === you ? "you" : person.id, screen)),
    onRename: async (id, label) => Boolean(await write(() => rename(id, label, screen))),
    onRemovePasskey: (person, id) => setRemoving(passkeyRemoval(person, id)),
  };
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

function RemoveDialog({
  removing,
  notice,
  busy,
  onConfirm,
  onCancel,
}: {
  removing: Removal;
  notice: string | null;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <ConfirmDialog
      title={removing.title}
      confirm="Remove"
      busyConfirm="Removing…"
      notice={notice}
      busy={busy}
      onConfirm={onConfirm}
      onCancel={() => {
        if (!busy) onCancel();
      }}
    >
      {removing.body}
    </ConfirmDialog>
  );
}

/** Keep the one-time result next to its action and reveal it after the list refreshes. */
function Invite({
  signedIn,
  busy,
  created,
  onInvite,
}: {
  signedIn: boolean;
  busy: boolean;
  created: NewInvite | null;
  onInvite: () => void;
}) {
  const result = useRef<HTMLDivElement>(null);
  const requestFocus = useRef<Element | null>(null);
  useEffect(() => {
    if (!created || busy) return;
    // Reveal the result without stealing focus or scrolling away from a control the caller moved to.
    if (document.activeElement === requestFocus.current) {
      result.current?.scrollIntoView({ block: "nearest" });
    }
    requestFocus.current = null;
  }, [created, busy]);

  if (!signedIn) return <p className="hint">{signInFirst}</p>;
  return (
    <>
      <div className="actions">
        <Button
          type="button"
          aria-disabled={busy || undefined}
          onClick={() => {
            if (busy) return;
            requestFocus.current = document.activeElement;
            onInvite();
          }}
        >
          Create invite code
        </Button>
      </div>
      {created ? (
        <div className="invite-code" role="status" ref={result}>
          <p>
            Give this code to the person you are inviting. It works once, until {day(created.expires_at)}, and is not
            shown again.
          </p>
          <code>{created.code}</code>
        </div>
      ) : null}
    </>
  );
}

function Banners({ messages }: { messages: (string | null)[] }) {
  return messages.map((message) => (message ? <Banner key={message}>{message}</Banner> : null));
}
