import type { Provider } from "../ai-providers/api";
import type { Choice, Choices, Model, Pick } from "./api";
import type { Role } from "./card";
import { GeneralLink } from "./general";

/** A provider whose list could not be read: repair the connection or try again. */
export function Failed({
  provider,
  name,
  manage,
  onRetry,
}: {
  provider: Provider;
  name: string;
  manage: string | null;
  onRetry: (id: string) => void;
}) {
  if (manage)
    return (
      <GeneralLink className="ai-row">
        <span>Manage provider ›</span>
        <span className="ai-gone">{manage}</span>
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
export function ModelRow({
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
      data-taken={taken ? (role === "preferred" ? "backup" : "preferred") : undefined}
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
