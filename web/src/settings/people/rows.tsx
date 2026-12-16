import type { ReactNode } from "react";
import { Button } from "../../ui";
import { Passkeys } from "./passkeys";
import {
  day,
  inviteLine,
  type NewInvite,
  type People,
  type Person,
  type ShownCode,
  signsInWith,
  until,
} from "./people";

/** A row's button, shown only to someone signed in: no one else may change who is in. */
type Change = { label: string; onClick: () => void };

function Row({
  title,
  detail,
  changes,
  busy,
  children,
}: {
  title: ReactNode;
  detail: string;
  changes: Change[];
  busy: boolean;
  children?: ReactNode;
}) {
  return (
    <article className="provider">
      <div>
        <p className="provider-name">{title}</p>
        <p>{detail}</p>
      </div>
      {changes.length ? (
        <div className="row-actions">
          {changes.map((change) => (
            <Button key={change.label} type="button" variant="secondary" disabled={busy} onClick={change.onClick}>
              {change.label}
            </Button>
          ))}
        </div>
      ) : null}
      {children}
    </article>
  );
}

/** What the people list asks the section to do. */
export type Handlers = {
  onRemove: (person: Person) => void;
  onWithdraw: (id: string) => void;
  /** Makes an "Add a device" code for you, or a recovery code for someone else. */
  onCode: (person: Person) => void;
  onRename: (id: string, label: string) => Promise<boolean>;
  onRemovePasskey: (person: Person, id: string) => void;
};

function PersonRow({
  person,
  you,
  signedIn,
  busy,
  handlers,
}: {
  person: Person;
  you: boolean;
  signedIn: boolean;
  busy: boolean;
  handlers: Handlers;
}) {
  const title = (
    <>
      {person.name}
      {you ? <span className="you"> · You</span> : null}
    </>
  );
  const changes = signedIn
    ? [
        { label: you ? "Add a device" : "Recovery code", onClick: () => handlers.onCode(person) },
        { label: "Remove", onClick: () => handlers.onRemove(person) },
      ]
    : [];
  return (
    <Row title={title} detail={signsInWith(person)} changes={changes} busy={busy}>
      <Passkeys
        person={person}
        own={you}
        signedIn={signedIn}
        busy={busy}
        onRename={handlers.onRename}
        onRemove={(id) => handlers.onRemovePasskey(person, id)}
      />
    </Row>
  );
}

export function CreatedCode({ created }: { created: NewInvite }) {
  return (
    <div className="invite-code" role="status">
      <p>
        Give this code to the person you are inviting. It works once, until {day(created.expires_at)}, and is not shown
        again.
      </p>
      <code>{created.code}</code>
    </div>
  );
}

/** A device or recovery code, shown once, with where it is entered. */
export function MadeCode({ shown, name }: { shown: ShownCode; name: string }) {
  const where = "On the sign-in page, under Adding a device?";
  const ends = `It works once, until ${until(shown.made.expires_at)}, and is not shown again.`;
  return (
    <div className="invite-code" role="status">
      <p>
        {shown.for === "you"
          ? `Enter this code on your new device. ${where} ${ends}`
          : `Give this recovery code to ${name}, to add a passkey to their profile. ${where} ${ends}`}
      </p>
      <code>{shown.made.code}</code>
    </div>
  );
}

/** Everyone with a profile, then the invites still open. Only someone signed in sees the buttons. */
export function Rows({
  list,
  busy,
  signedIn,
  handlers,
}: {
  list: People;
  busy: boolean;
  signedIn: boolean;
  handlers: Handlers;
}) {
  return (
    <div className="providers">
      {list.people.map((person) => (
        <PersonRow
          key={person.id}
          person={person}
          you={person.id === list.you}
          signedIn={signedIn}
          busy={busy}
          handlers={handlers}
        />
      ))}
      {list.invites.map((open) => (
        <Row
          key={open.id}
          title="Invite code"
          detail={inviteLine(open)}
          busy={busy}
          changes={signedIn ? [{ label: "Withdraw", onClick: () => handlers.onWithdraw(open.id) }] : []}
        />
      ))}
    </div>
  );
}
