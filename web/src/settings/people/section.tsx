import { useState } from "react";
import { useAccess } from "../../access";
import { ConfirmDialog } from "../../confirm-dialog";
import { useStandaloneFilament } from "../../filament/host";
import { Banner } from "../../ui";
import { SettingsHeading } from "../heading";
import { Invite } from "./invite";
import { lastPasskey, lastProfile, type Person, type ShownCode } from "./people";
import "./people.css";
import { invite, load, makeCode, remove, rename, type Screen } from "./requests";
import { type Handlers, MadeCode, Rows } from "./rows";
import { usePeopleScreen, useWrite } from "./state";

/** A profile or passkey waiting for the remover to confirm. */
type Removal = { title: string; body: string; path: string; last: string };

type Write = <T>(work: () => Promise<T>) => Promise<T | undefined>;

export function People() {
  const admin = useAccess().role === "admin";
  const personalHelp = useStandaloneFilament()
    ? "Passkeys and recovery codes for your own profile. Only you can change them."
    : "Manage your passkeys and save a personal recovery code.";
  const people = usePeopleScreen();
  const { error, notice, setNotice, screen } = people;
  const { busy, write } = useWrite(() => setNotice(null));
  const [removing, setRemoving] = useState<Removal | null>(null);

  return (
    <section className="settings-card people">
      <SettingsHeading title={admin ? "People" : "My devices"} scope={admin ? "Workshop" : "Your profile"}>
        {admin
          ? "Invite Members and manage access. Only a profile’s owner can manage its sign-in methods."
          : personalHelp}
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
  const admin = useAccess().role === "admin";
  if (!list) return null;
  const signedIn = Boolean(list.you);
  const handlers = handlersFor(screen, write, setRemoving);
  return (
    <>
      <Rows list={list} busy={busy} signedIn={signedIn} handlers={handlers} />
      {code && <MadeCode shown={code} dismiss={() => screen.setCode(null)} />}
      {admin && (
        <Invite signedIn={signedIn} busy={busy} created={created} onInvite={() => void write(() => invite(screen))} />
      )}
    </>
  );
}

function handlersFor(screen: Screen, write: Write, setRemoving: (removal: Removal) => void): Handlers {
  return {
    onRemove: (person) => setRemoving(profileRemoval(person)),
    onWithdraw: (id) => void write(() => remove(`/api/people/invites/${id}`, screen)),
    onCode: (purpose: ShownCode["for"]) => void write(() => makeCode(purpose, screen)),
    onChanged: (notice) => {
      screen.setNotice(notice ?? "");
      return load(screen);
    },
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
