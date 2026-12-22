import { Button } from "../../ui";
import { type Kind, kindLabel, type Provider } from "./api";

/** How a kind is connected: by its API key, by signing in to a subscription, or by a server's address. */
type By = "key" | "subscription" | "address";

const kinds: { kind: Kind; by: By; detail: string }[] = [
  { kind: "anthropic", by: "key", detail: "Native API · HTTPS · API key" },
  { kind: "openai", by: "key", detail: "Native API · HTTPS · API key" },
  { kind: "gemini", by: "key", detail: "Native API · HTTPS · API key" },
  { kind: "xai", by: "key", detail: "Native API · HTTPS · API key" },
  { kind: "chatgpt", by: "subscription", detail: "Subscription · Sign in with ChatGPT" },
  {
    kind: "openai_compatible",
    by: "address",
    detail: "Ollama, LM Studio, vLLM or OpenRouter · Address and optional key",
  },
];

/** Whether `kind` is a native provider already connected: one has no address, so it is connected only once. */
function taken(kind: Kind, connected: Provider[]) {
  return kind !== "openai_compatible" && connected.some((provider) => provider.kind === kind);
}

export function ChooseKind({
  connected,
  onChoose,
  onCancel,
}: {
  connected: Provider[];
  onChoose: (kind: Kind) => void;
  onCancel: () => void;
}) {
  return (
    <div className="ai-panel">
      <p className="ai-eyebrow">Add a provider / Your profile</p>
      <h3>Choose a provider</h3>
      <p className="quiet">Your profile · only you can use it</p>
      <ul className="ai-list" aria-label="Provider kinds">
        {kinds.map(({ kind, by, detail }) => (
          <li key={kind}>
            <KindRow kind={kind} by={by} detail={detail} taken={taken(kind, connected)} onChoose={onChoose} />
          </li>
        ))}
      </ul>
      <div className="actions">
        <Button type="button" variant="secondary" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </div>
  );
}

function KindRow({
  kind,
  by,
  detail,
  taken,
  onChoose,
}: {
  kind: Kind;
  by: By;
  detail: string;
  taken: boolean;
  onChoose: (kind: Kind) => void;
}) {
  return (
    <button
      type="button"
      className="ai-row"
      data-connects-by={by}
      data-taken={taken ? "connected" : undefined}
      disabled={taken}
      onClick={() => onChoose(kind)}
    >
      <span>{kindLabel[kind]}</span>
      <span className="quiet">{taken ? "Already connected" : detail}</span>
    </button>
  );
}
