import { Button } from "../../ui";
import { kindLabel } from "../ai-providers/api";
import type { Choice, Choices } from "./api";
import { type Listing, listed } from "./listings";

export type Role = "preferred" | "backup";

const reads =
  "Bambu Lab and Prusa invoices are still read without AI. The backup is used automatically whenever the preferred model fails, and the import says which model read it.";

/** The choices as the card shows them, once a preferred model is chosen. */
export function Chosen({
  choices,
  listings,
  busy,
  onChoose,
  onRemoveBackup,
}: {
  choices: Choices & { preferred: Choice };
  listings: Record<string, Listing>;
  busy: boolean;
  onChoose: (role: Role) => void;
  onRemoveBackup: () => void;
}) {
  const { preferred, backup } = choices;
  const shown = (choice: Choice) => listed(listings[choice.provider], choice.model);
  const preferredGone = shown(preferred) === null;
  const backupGone = backup !== null && shown(backup) === null;
  return (
    <div className="ai-panel">
      <ul className="ai-list" aria-label="Invoice models">
        <li>
          <ChoiceRow
            label="Preferred model"
            choice={preferred}
            listings={listings}
            busy={busy}
            onOpen={() => onChoose("preferred")}
          />
        </li>
        <li>
          <ChoiceRow
            label="Backup model"
            choice={backup}
            listings={listings}
            busy={busy}
            onOpen={() => onChoose("backup")}
          />
        </li>
      </ul>
      <p>{about(backup !== null, preferredGone, backupGone)}</p>
      <div className="actions">
        {backup ? (
          <Button type="button" disabled={busy} onClick={onRemoveBackup}>
            Remove backup
          </Button>
        ) : (
          <Button type="button" disabled={busy} onClick={() => onChoose("backup")}>
            Add a backup model
          </Button>
        )}
      </div>
    </div>
  );
}

/** What the card says under the rows: what a model is for, or why one can't be used now. */
function about(hasBackup: boolean, preferredGone: boolean, backupGone: boolean) {
  if (preferredGone && backupGone)
    return "Neither model can be used right now, so invoices that need AI can’t be read. Choose another preferred model, or another backup.";
  if (preferredGone && hasBackup)
    return "Your preferred model can’t be used right now, so imports use the backup and say why. Choose another preferred model, or clear it to make the backup your preferred model.";
  if (preferredGone)
    return "Your preferred model can’t be used right now, so invoices that need AI can’t be read. Choose another preferred model.";
  if (backupGone)
    return "Your backup model can’t be used right now, so there is nothing to fall back on if the preferred model fails. Choose another backup, or remove it.";
  if (hasBackup)
    return `The preferred model reads photos and unrecognized documents. The backup is there for when the preferred model can't be used. ${reads} If you clear the preferred model, the backup becomes the preferred one.`;
  return `Used for photos and unrecognized documents. You can add a backup model for when the preferred one can't be used. ${reads}`;
}

function ChoiceRow({
  label,
  choice,
  listings,
  busy,
  onOpen,
}: {
  label: string;
  choice: Choice | null;
  listings: Record<string, Listing>;
  busy: boolean;
  onOpen: () => void;
}) {
  const listing = choice ? listings[choice.provider] : undefined;
  const model = choice ? listed(listing, choice.model) : undefined;
  return (
    <button type="button" className="ai-row" data-chosen={choice?.model ?? "none"} disabled={busy} onClick={onOpen}>
      <span>{label} ›</span>
      {choice === null ? (
        <span className="quiet">None · Optional</span>
      ) : listing?.state === "failed" && listing.manage ? (
        <span className="ai-gone">{choice.model} · Connection unavailable · Choose another</span>
      ) : model === null ? (
        <span className="ai-gone">
          {choice.model} · {kindLabel[choice.kind]} no longer lists this model · Choose another
        </span>
      ) : (
        <span className="quiet">{model?.name ?? choice.model}</span>
      )}
    </button>
  );
}

/** Before a preferred model is chosen: no backup can be added yet. */
export function NoModel({ onChoose }: { onChoose: () => void }) {
  return (
    <div className="ai-panel">
      <h3>No model chosen</h3>
      <button type="button" className="ai-row" disabled>
        <span>Backup model</span>
        <span>Choose a preferred model first</span>
      </button>
      <p>Choose which model reads your invoices. A backup model can be added once a preferred model is chosen.</p>
      <div className="actions">
        <Button type="button" onClick={onChoose}>
          Choose a model
        </Button>
      </div>
    </div>
  );
}
