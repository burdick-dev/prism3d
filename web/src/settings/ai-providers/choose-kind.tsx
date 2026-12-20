import { Button } from "../../ui";
import { type Kind, kindLabel, type Provider } from "./api";

const kinds: { kind: Kind; detail: string }[] = [
  { kind: "anthropic", detail: "Native API · HTTPS · API key" },
  { kind: "openai", detail: "Native API · HTTPS · API key" },
  { kind: "gemini", detail: "Native API · HTTPS · API key" },
  { kind: "xai", detail: "Native API · HTTPS · API key" },
  { kind: "chatgpt", detail: "Subscription · Sign in with ChatGPT" },
  { kind: "openai_compatible", detail: "Ollama, LM Studio, vLLM or OpenRouter · Address and optional key" },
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
        {kinds.map(({ kind, detail }) => (
          <li key={kind}>
            <KindRow kind={kind} detail={detail} taken={taken(kind, connected)} onChoose={onChoose} />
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
  detail,
  taken,
  onChoose,
}: {
  kind: Kind;
  detail: string;
  taken: boolean;
  onChoose: (kind: Kind) => void;
}) {
  return (
    <button type="button" className="ai-row" disabled={taken} onClick={() => onChoose(kind)}>
      <span>{kindLabel[kind]}</span>
      <span className="quiet">{taken ? "Already connected" : detail}</span>
    </button>
  );
}
