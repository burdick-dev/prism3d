import { useContext, useState } from "react";
import { DialogVisibility } from "../../dialog-visibility";
import { useStandaloneFilament } from "../../filament/host";
import { Banner, Button } from "../../ui";
import { SettingsHeading } from "../heading";
import { useResource } from "../home-assistant/use-resource";
import { signInToSettings } from "../paths";
import { type Change, type Choice, type Choices, changeChoices, readSetup, type Setup } from "./api";
import { Chosen, NoModel, type Role } from "./card";
import { Chooser } from "./chooser";
import { GeneralLink } from "./general";
import { useListings } from "./listings";
import "../ai-providers/ai-providers.css";
import "./invoice-models.css";

export function InvoiceModels() {
  const title = useStandaloneFilament() ? "Invoice reading" : "Model for reading invoices";
  // General may have added, moved or removed a connection since the last visit.
  const visible = useContext(DialogVisibility);
  const { result, retry, update } = useResource(readSetup, visible);
  const signedOut = result?.ok === false && result.status === 401;
  // One card throughout, so the settings columns keep measuring it as its content changes.
  return (
    <section className="settings-card ai-settings" aria-label="Invoice reading">
      <SettingsHeading title={title} scope={signedOut ? undefined : "Your profile"} />
      {result === null ? (
        <p className="quiet" role="status">
          Loading your model choice…
        </p>
      ) : result.ok ? (
        <Choosing setup={result.data} onSaved={(choices) => update((setup) => ({ ...setup, choices }))} />
      ) : signedOut ? (
        <SignedOut />
      ) : (
        <div className="ai-panel">
          <Banner>{result.error}</Banner>
          <Button type="button" variant="secondary" onClick={retry}>
            Retry
          </Button>
        </div>
      )}
    </section>
  );
}

/** In a workshop open without sign-in, a model is chosen only by a profile. */
function SignedOut() {
  return (
    <div className="ai-panel">
      <h3>Sign in to choose a model</h3>
      <p>Sign in with your profile to choose the model that reads your invoices. The choice belongs to your profile.</p>
      <div className="actions">
        <Button type="button" onClick={signInToSettings}>
          Sign in
        </Button>
      </div>
    </div>
  );
}

function NoProvider() {
  return (
    <div className="ai-panel">
      <h3>No provider you can use</h3>
      <p>
        Bambu Lab and Prusa invoices are read without AI. Photos and unrecognized documents need a provider of your own
        or a shared local service. Nobody else’s provider or plan is used for you. Connect a provider in General
        settings.
      </p>
      <div className="actions">
        <GeneralLink className="ai-link-button">Connect a provider</GeneralLink>
      </div>
    </div>
  );
}

function hasPreferred(choices: Choices): choices is Choices & { preferred: Choice } {
  return choices.preferred !== null;
}

function Choosing({ setup: { providers, choices }, onSaved }: { setup: Setup; onSaved: (choices: Choices) => void }) {
  const [choosing, setChoosing] = useState<Role | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const visible = useContext(DialogVisibility);
  // The lists are read only while someone looks: for the chooser, or to see a chosen model is still listed.
  const wanted = choosing ? providers.map(({ id }) => id) : chosenOn(choices);
  const { listings, retry } = useListings(wanted, visible);

  async function save(change: Change) {
    setPending(true);
    setError(null);
    const saved = await changeChoices(change);
    setPending(false);
    if (!saved.ok) return setError(saved.error);
    onSaved(saved.data);
    setChoosing(null);
  }
  function choose(role: Role) {
    setError(null);
    setChoosing(role);
  }

  if (providers.length === 0) return <NoProvider />;
  if (choosing)
    return (
      <Chooser
        role={choosing}
        choices={choices}
        providers={providers}
        listings={listings}
        error={error}
        busy={pending}
        onPick={(pick) => void save({ [choosing]: pick })}
        onRetry={retry}
        onCancel={() => setChoosing(null)}
      />
    );
  if (!hasPreferred(choices)) return <NoModel onChoose={() => choose("preferred")} />;
  return (
    <>
      {error ? <Banner>{error}</Banner> : null}
      <Chosen
        choices={choices}
        listings={listings}
        busy={pending}
        onChoose={choose}
        onRemoveBackup={() => void save({ backup: null })}
      />
    </>
  );
}

/** The connections the chosen models are on. */
function chosenOn({ preferred, backup }: Choices) {
  return [...new Set([preferred, backup].flatMap((choice) => (choice ? [choice.provider] : [])))];
}
