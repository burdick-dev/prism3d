import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner } from "../../ui";
import { SettingsHeading } from "../heading";
import { Invite } from "./invite";
import { lastPasskey, lastProfile, type Person, type ShownCode } from "./people";
import "./people.css";
import { invite, makeCode, remove, rename, type Screen } from "./requests";
import { type Handlers, MadeCode, Rows } from "./rows";
import { usePeopleScreen, useWrite } from "./state";

/** A profile or passkey waiting for the remover to confirm. */
type Removal = { title: string; body: string; path: string; last: string };

type Write = <T>(work: () => Promise<T>) => Promise<T | undefined>;

export function People() {
  const people = usePeopleScreen();
  const { error, notice, setNotice, screen } = people;
  const { busy, write } = useWrite(() => setNotice(null));
  const [removing, setRemoving] = useState<Removal | null>(null);

  return (
    <section className="settings-card people">
      <SettingsHeading title="People" scope="Workshop">
        Everyone here can run the workshop, invite people and remove anyone. Prism3D keeps only the name each person
        chose.
      </SettingsHeading>
      <Banners messages={[error, removing ? null : notice]} />
      <PeopleRoster state={people} busy={busy} write={write} setRemoving={setRemoving} />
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

function PeopleRoster({
  state: { list, created, code, screen },
  busy,
  write,
  setRemoving,
}: {
  state: Pick<ReturnType<typeof usePeopleScreen>, "list" | "created" | "code" | "screen">;
  busy: boolean;
  write: Write;
  setRemoving: (removal: Removal | null) => void;
}) {
  if (!list) return null;
  const signedIn = Boolean(list.you);
  const handlers = handlersFor(screen, write, list.you, setRemoving);
  return (
    <>
      <Rows list={list} busy={busy} signedIn={signedIn} handlers={handlers} />
      <DeviceCode code={code} people={list.people} />
      <Invite signedIn={signedIn} busy={busy} created={created} onInvite={() => void write(() => invite(screen))} />
    </>
  );
}

function DeviceCode({ code, people }: { code: ShownCode | null; people: Person[] }) {
  if (!code) return null;
  const person = people.find((entry) => entry.id === code.for);
  return <MadeCode shown={code} name={person?.name ?? ""} />;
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

function Banners({ messages }: { messages: (string | null)[] }) {
  return messages.map((message) => (message ? <Banner key={message}>{message}</Banner> : null));
}
