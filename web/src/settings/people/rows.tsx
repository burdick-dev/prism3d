import type { ReactNode } from "react";
import { Button } from "../../ui";
import { day, type Invite, inviteLine, type NewInvite, type People, type Person, signsInWith } from "./people";

/** A row's button, shown only to someone signed in: no one else may change who is in. */
type Change = { label: string; busy: boolean; onClick: () => void } | null;

function Row({ title, detail, change }: { title: ReactNode; detail: string; change: Change }) {
  return (
    <article className="provider">
      <div>
        <p className="provider-name">{title}</p>
        <p>{detail}</p>
      </div>
      {change ? (
        <Button type="button" variant="secondary" disabled={change.busy} onClick={change.onClick}>
          {change.label}
        </Button>
      ) : null}
    </article>
  );
}

function PersonRow({ person, you, change }: { person: Person; you: boolean; change: Change }) {
  const title = (
    <>
      {person.name}
      {you ? <span className="you"> · You</span> : null}
    </>
  );
  return <Row title={title} detail={signsInWith(person)} change={change} />;
}

function InviteRow({ invite, change }: { invite: Invite; change: Change }) {
  return <Row title="Invite code" detail={inviteLine(invite)} change={change} />;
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

/** Everyone with a profile, then the invites still open. Only someone signed in sees the buttons. */
export function Rows({
  list,
  busy,
  signedIn,
  onRemove,
  onWithdraw,
}: {
  list: People;
  busy: boolean;
  signedIn: boolean;
  onRemove: (person: Person) => void;
  onWithdraw: (id: string) => void;
}) {
  return (
    <div className="providers">
      {list.people.map((person) => (
        <PersonRow
          key={person.id}
          person={person}
          you={person.id === list.you}
          change={signedIn ? { label: "Remove", busy, onClick: () => onRemove(person) } : null}
        />
      ))}
      {list.invites.map((open) => (
        <InviteRow
          key={open.id}
          invite={open}
          change={signedIn ? { label: "Withdraw", busy, onClick: () => onWithdraw(open.id) } : null}
        />
      ))}
    </div>
  );
}
