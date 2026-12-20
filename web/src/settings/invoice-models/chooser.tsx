import { Button } from "../../ui";
import { kindLabel, type Provider, providerName } from "../ai-providers/api";
import type { Choice, Choices, Model, Pick } from "./api";
import type { Role } from "./card";
import { GeneralLink } from "./general";
import type { Listing } from "./listings";

/** Choosing the preferred or backup model from every list the person's providers give. */
export function Chooser({
  role,
  choices,
  providers,
  listings,
  error,
  busy,
  onPick,
  onRetry,
  onCancel,
}: {
  role: Role;
  choices: Choices;
  providers: Provider[];
  listings: Record<string, Listing>;
  error: string | null;
  busy: boolean;
  onPick: (pick: Pick | null) => void;
  onRetry: (provider: string) => void;
  onCancel: () => void;
}) {
  const reading = providers.some(({ id }) => (listings[id]?.state ?? "reading") === "reading");
  return (
    <div className="ai-panel">
      <p className="ai-eyebrow">{role === "preferred" ? "Preferred" : "Backup"} model for reading invoices</p>
      {error ? (
        <p className="ai-gone" role="alert">
          {error}
        </p>
      ) : null}
      {reading ? (
        <p className="quiet" role="status">
          Getting models from your providers and the shared local service…
        </p>
      ) : (
        <Lists
          role={role}
          choices={choices}
          providers={providers}
          listings={listings}
          busy={busy}
          onPick={onPick}
          onRetry={onRetry}
        />
      )}
      <div className="actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </div>
  );
}

type ListsProps = {
  role: Role;
  choices: Choices;
  providers: Provider[];
  listings: Record<string, Listing>;
  busy: boolean;
  onPick: (pick: Pick | null) => void;
  onRetry: (provider: string) => void;
};

function Lists({ role, choices, providers, listings, busy, onPick, onRetry }: ListsProps) {
  const models = providers.reduce((count, { id }) => count + modelsOf(listings[id]).length, 0);
  const failed = providers.filter(({ id }) => listings[id]?.state === "failed").length;
  return (
    <>
      <h3>Models from your providers</h3>
      <p className="quiet">
        Your providers and the shared local service · {models} {models === 1 ? "model" : "models"}
        {failed ? ` · ${failed} ${failed === 1 ? "provider" : "providers"} could not be read` : ""}
      </p>
      <p>
        This is the list your own providers and the shared local service give. Nobody else’s providers appear here.
        Prism3D does not sort or filter it by what a model can do.
      </p>
      <None role={role} choices={choices} backup={backupName(choices, listings)} busy={busy} onPick={onPick} />
      {providers.map((provider) => (
        <Group
          key={provider.id}
          role={role}
          choices={choices}
          provider={provider}
          listing={listings[provider.id]}
          busy={busy}
          onPick={onPick}
          onRetry={onRetry}
        />
      ))}
      <p className="quiet">
        If a chosen model turns out not to read images, the invoice import says so and lets you choose a different one.
      </p>
    </>
  );
}

/** The backup's name as its provider lists it, else its id. */
function backupName({ backup }: Choices, listings: Record<string, Listing>) {
  if (!backup) return "";
  return modelsOf(listings[backup.provider]).find(({ id }) => id === backup.model)?.name ?? backup.model;
}

function modelsOf(listing: Listing | undefined): Model[] {
  return listing?.state === "listed" ? listing.models : [];
}

/** The row that clears the role: no backup, or no preferred model once one is chosen. */
function None({
  role,
  choices,
  backup,
  busy,
  onPick,
}: {
  role: Role;
  choices: Choices;
  backup: string;
  busy: boolean;
  onPick: (pick: null) => void;
}) {
  if (role === "preferred" && !choices.preferred) return null;
  const [label, detail] =
    role === "backup"
      ? ["No backup", "Use the preferred model only"]
      : [
          "No preferred model",
          choices.backup
            ? `Your backup, ${backup}, becomes the preferred model`
            : "Invoices are not read with AI until you choose one",
        ];
  return (
    <button type="button" className="ai-row" disabled={busy} onClick={() => onPick(null)}>
      <span>{label} ›</span>
      <span className="quiet">{detail}</span>
    </button>
  );
}

function Group({
  role,
  choices,
  provider,
  listing,
  busy,
  onPick,
  onRetry,
}: Omit<ListsProps, "providers" | "listings"> & { provider: Provider; listing: Listing | undefined }) {
  const name = kindLabel[provider.kind];
  return (
    <section className="ai-group" aria-label={providerName(provider)}>
      <p className="ai-eyebrow">
        {name} · {provider.shared ? "Shared local service" : "Your provider"}
      </p>
      {provider.address ? <p className="ai-address quiet">{provider.address}</p> : null}
      {listing?.state === "failed" ? (
        <Failed provider={provider} name={name} refused={listing.refused} onRetry={onRetry} />
      ) : (
        <ul className="ai-list">
          {modelsOf(listing).map((model) => (
            <li key={model.id}>
              <ModelRow
                role={role}
                choices={choices}
                provider={provider.id}
                model={model}
                busy={busy}
                onPick={onPick}
              />
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function Failed({
  provider,
  name,
  refused,
  onRetry,
}: {
  provider: Provider;
  name: string;
  refused: boolean;
  onRetry: (id: string) => void;
}) {
  if (refused)
    return (
      <GeneralLink className="ai-row">
        <span>Manage provider ›</span>
        <span className="ai-gone">{name} refused the saved key, so its models are not listed.</span>
      </GeneralLink>
    );
  return (
    <button type="button" className="ai-row" onClick={() => onRetry(provider.id)}>
      <span>Try again ›</span>
      <span className="ai-gone">Could not reach {name}, so its models are not listed.</span>
    </button>
  );
}

function on(choice: Choice | null, provider: string, model: Model) {
  return choice?.provider === provider && choice.model === model.id;
}

/** A model to choose; the other role's model is greyed out, and the current one marked. */
function ModelRow({
  role,
  choices,
  provider,
  model,
  busy,
  onPick,
}: {
  role: Role;
  choices: Choices;
  provider: string;
  model: Model;
  busy: boolean;
  onPick: (pick: Pick) => void;
}) {
  const other = role === "preferred" ? choices.backup : choices.preferred;
  const taken = on(other, provider, model);
  const current = on(choices[role], provider, model);
  return (
    <button
      type="button"
      className="ai-row"
      disabled={busy || taken}
      onClick={() => onPick({ provider, model: model.id })}
    >
      <span>
        {model.name}
        {taken ? "" : " ›"}
      </span>
      <span className="quiet">
        {taken ? `Already your ${role === "preferred" ? "backup" : "preferred"} model` : model.id}
        {current ? " · Current" : ""}
      </span>
    </button>
  );
}
