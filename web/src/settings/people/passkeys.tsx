import { type FormEvent, useState } from "react";
import { Button } from "../../ui";
import { type Passkey, type Person, passkeyLine } from "./people";

/**
 * A profile's passkeys. Its owner renames them; anyone signed in removes one that was lost, but
 * never the last: that one goes with the profile.
 */
export function Passkeys({
  person,
  own,
  signedIn,
  busy,
  onRename,
  onRemove,
}: {
  person: Person;
  own: boolean;
  signedIn: boolean;
  busy: boolean;
  onRename: (id: string, label: string) => Promise<boolean>;
  onRemove: (id: string) => void;
}) {
  if (!person.passkeys.length) return null;
  const removable = signedIn && person.passkeys.length > 1;
  return (
    <ul className="passkeys" aria-label={`${person.name}'s passkeys`}>
      {person.passkeys.map((passkey) => (
        <PasskeyRow
          key={passkey.id}
          passkey={passkey}
          renamable={signedIn && own}
          removable={removable}
          busy={busy}
          onRename={(label) => onRename(passkey.id, label)}
          onRemove={() => onRemove(passkey.id)}
        />
      ))}
    </ul>
  );
}

function PasskeyRow({
  passkey,
  renamable,
  removable,
  busy,
  onRename,
  onRemove,
}: {
  passkey: Passkey;
  renamable: boolean;
  removable: boolean;
  busy: boolean;
  onRename: (label: string) => Promise<boolean>;
  onRemove: () => void;
}) {
  const [editing, setEditing] = useState(false);
  if (editing) return <RenameForm passkey={passkey} busy={busy} onRename={onRename} onDone={() => setEditing(false)} />;
  return (
    <li className="passkey">
      <div>
        <p className="provider-name">{passkey.label}</p>
        <p>{passkeyLine(passkey)}</p>
      </div>
      {renamable || removable ? (
        <div className="row-actions">
          {renamable ? (
            <Button type="button" variant="secondary" disabled={busy} onClick={() => setEditing(true)}>
              Rename
            </Button>
          ) : null}
          {removable ? (
            <Button type="button" variant="secondary" disabled={busy} onClick={onRemove}>
              Remove
            </Button>
          ) : null}
        </div>
      ) : null}
    </li>
  );
}

/** The passkey's name in place, editable, until it is saved or left as it was. */
function RenameForm({
  passkey,
  busy,
  onRename,
  onDone,
}: {
  passkey: Passkey;
  busy: boolean;
  onRename: (label: string) => Promise<boolean>;
  onDone: () => void;
}) {
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const label = String(new FormData(event.currentTarget).get("label") ?? "").trim();
    if (await onRename(label)) onDone();
  }
  return (
    <li className="passkey">
      <form className="rename" onSubmit={(event) => void submit(event)}>
        <label>
          Passkey name
          <input name="label" defaultValue={passkey.label} required maxLength={60} autoComplete="off" />
        </label>
        <div className="row-actions">
          <Button type="submit" disabled={busy}>
            Save
          </Button>
          <Button type="button" variant="secondary" disabled={busy} onClick={onDone}>
            Cancel
          </Button>
        </div>
      </form>
    </li>
  );
}
