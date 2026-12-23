import type { ReactNode } from "react";
import { useAccess } from "../../access";
import { useStandaloneFilament } from "../../filament/host";
import { Button } from "../../ui";
import { AccessEditor } from "./access-editor";
import { Passkeys } from "./passkeys";
import { inviteLine, type People, type Person, type ShownCode, signsInWith, until } from "./people";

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
  onCode: (purpose: ShownCode["for"]) => void;
  onChanged: (notice?: string) => Promise<void>;
  onRename: (id: string, label: string) => Promise<boolean>;
  onRemovePasskey: (person: Person, id: string) => void;
};

function roleName(person: Person) {
  if (person.suspended) return "Suspended";
  return person.workshop_role === "admin" ? "Admin" : "Member";
}

function PersonTitle({ person, you, admin }: { person: Person; you: boolean; admin: boolean }) {
  const standalone = useStandaloneFilament();
  return (
    <>
      {person.name}
      {you ? <span className="you"> · You</span> : null}
      {(admin || !standalone) && <span className="role-badge">{roleName(person)}</span>}
    </>
  );
}

function PersonRow({
  person,
  you,
  admin,
  busy,
  handlers,
}: {
  person: Person;
  you: boolean;
  admin: boolean;
  busy: boolean;
  handlers: Handlers;
}) {
  const changes: Change[] = [];
  if (you) {
    changes.push({ label: "Add a device", onClick: () => handlers.onCode("you") });
    changes.push({ label: "Recovery code", onClick: () => handlers.onCode(person.id) });
  }
  if (admin) changes.push({ label: "Remove", onClick: () => handlers.onRemove(person) });
  return (
    <Row
      title={<PersonTitle person={person} you={you} admin={admin} />}
      detail={you ? signsInWith(person) : "Personal sign-in methods are private."}
      changes={changes}
      busy={busy}
    >
      {admin && <AccessEditor key={person.access_version} person={person} own={you} onChanged={handlers.onChanged} />}
      {you && (
        <Passkeys
          person={person}
          own={you}
          signedIn={you}
          busy={busy}
          onRename={handlers.onRename}
          onRemove={(id) => handlers.onRemovePasskey(person, id)}
        />
      )}
    </Row>
  );
}

/** A device or recovery code, shown once, with where it is entered. */
export function MadeCode({ shown, dismiss }: { shown: ShownCode; dismiss: () => void }) {
  return (
    <div className="invite-code" role="status" data-code={shown.made.expires_at ? "device" : "recovery"}>
      <p>
        {shown.made.expires_at
          ? `Enter this code on your new device. It works once, until ${until(shown.made.expires_at)}.`
          : "Save this recovery code offline. It replaces your previous code. Using it replaces all passkeys and signs out your other sessions."}{" "}
        Enter it under Adding a device? on the sign-in page. It will not be shown again.
      </p>
      <code>{shown.made.code}</code>
      <Button type="button" variant="secondary" onClick={dismiss}>
        Done
      </Button>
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
  const admin = useAccess().role === "admin" && signedIn;
  return (
    <div className="providers">
      {list.people
        .filter((person) => admin || person.id === list.you)
        .map((person) => (
          <PersonRow
            key={person.id}
            person={person}
            you={person.id === list.you}
            admin={admin}
            busy={busy}
            handlers={handlers}
          />
        ))}
      {admin &&
        list.invites.map((open) => (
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
