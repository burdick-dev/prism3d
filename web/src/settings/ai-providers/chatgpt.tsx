import { useCallback, useEffect, useRef, useState } from "react";
import { Banner, Button, Field } from "../../ui";
import { finishChatgpt, manageUsage, type Provider, startChatgpt } from "./api";

type Step = "open" | "paste" | "finishing";
type Failure = { message: string; code?: string };

type Props = {
  /** The saved sign-in a new one replaces once it completes, when signing in again. */
  replacing?: Provider;
  /** Why the providers may have changed unseen: they could not be read again after a stopped finish. */
  error?: string | null;
  onSignedIn: (provider: Provider) => void;
  /**
   * After a stopped finish, or one refused because ChatGPT changed meanwhile: ChatGPT is shown as the server has it
   * now, if that is not what the sign-in started from. Resolves true when something else is shown.
   */
  onSettled: (why?: string) => Promise<boolean>;
  onBack: () => void;
};

const nothingSaved = "Nothing was saved.";

/**
 * Sign in with ChatGPT, as OpenAI's open-source route has it: ChatGPT sends the browser to an address on the
 * person's own computer, which doesn't load because Prism3D runs on a server, and the person pastes it back here.
 */
function useSignIn({ replacing, onSignedIn, onSettled }: Pick<Props, "replacing" | "onSignedIn" | "onSettled">) {
  const [address, setAddress] = useState<string | null>(null);
  const [unopened, setUnopened] = useState<string | null>(null);
  const [step, setStep] = useState<Step>("open");
  const [failure, setFailure] = useState<Failure | null>(null);
  const finishing = useRef<AbortController | null>(null);

  /** A sign-in of its own for the next tab opened: one that failed to finish can't be finished again. */
  const renew = useCallback(async () => {
    setAddress(null);
    const started = await startChatgpt(replacing);
    setUnopened(started.ok ? null : started.error);
    if (started.ok) setAddress(started.data.address);
  }, [replacing]);

  useEffect(() => {
    void renew();
  }, [renew]);

  async function finish(pasted: string) {
    const controller = new AbortController();
    finishing.current = controller;
    setFailure(null);
    setStep("finishing");
    const result = await finishChatgpt(pasted.trim(), controller.signal);
    finishing.current = null;
    if (result.ok) return onSignedIn(result.data);
    setStep("paste");
    const overtaken = result.code === "provider_changed" ? result.error : undefined;
    const settling = controller.signal.aborted || overtaken !== undefined;
    if (settling && (await onSettled(overtaken))) return;
    if (!controller.signal.aborted) {
      setFailure({ message: result.status ? `${result.error} ${nothingSaved}` : result.error, code: result.code });
    }
    void renew();
  }

  return {
    address,
    unopened,
    step,
    failure,
    renew,
    finish,
    go: (next: Step) => {
      setFailure(null);
      setStep(next);
    },
    cancel: () => finishing.current?.abort(),
    edited: () => setFailure(null),
  };
}

type SignIn = ReturnType<typeof useSignIn>;

export function ChatgptSignIn(props: Props) {
  const signIn = useSignIn(props);
  if (signIn.step === "finishing") return <Finishing onCancel={signIn.cancel} />;
  if (signIn.step === "paste") return <Paste signIn={signIn} error={props.error} />;
  return <Open signIn={signIn} replacing={props.replacing} onBack={props.onBack} />;
}

/** Opens ChatGPT's sign-in in a new tab: a link, so no browser blocks it as a pop-up. */
function OpenLink({
  address,
  secondary,
  onOpen,
}: {
  address: string | null;
  secondary?: boolean;
  onOpen?: () => void;
}) {
  const label = secondary ? "Open sign-in again" : "Continue with ChatGPT";
  const className = secondary ? "ai-link-button secondary" : "ai-link-button";
  if (!address) {
    return (
      <span className={`${className} disabled`} aria-disabled="true">
        {label}
      </span>
    );
  }
  return (
    <a className={className} href={address} target="_blank" rel="noreferrer" onClick={onOpen}>
      {label}
    </a>
  );
}

function Open({ signIn, replacing, onBack }: { signIn: SignIn; replacing?: Provider; onBack: () => void }) {
  const words = replacing
    ? { heading: "Sign in to ChatGPT again", back: "Cancel" }
    : { heading: "Connect ChatGPT", back: "Change provider" };
  return (
    <div className="ai-panel">
      <p className="ai-eyebrow">Subscription / Sign in with ChatGPT</p>
      <h3>{words.heading}</h3>
      <p className="quiet">Server connection · every profile can use it</p>
      <p>
        Prism3D uses your ChatGPT plan. Every profile’s requests count toward your plan’s usage; you can cap Prism3D’s
        weekly share in ChatGPT.
      </p>
      <p className="quiet">
        Opening sign-in starts a new tab at ChatGPT. After you approve Prism3D there, the browser is sent to an address
        on its own computer, which won’t load because Prism3D runs on your server. You copy that address back here to
        finish. Nothing is saved until the sign-in completes. This is separate from an OpenAI API key connection. Both
        can be connected.
      </p>
      {signIn.unopened ? <Banner>{signIn.unopened}</Banner> : null}
      <div className="actions">
        <OpenAction signIn={signIn} />
        <Button type="button" variant="secondary" onClick={onBack}>
          {words.back}
        </Button>
      </div>
    </div>
  );
}

/** Continue with ChatGPT, or Try again when the sign-in could not start. */
function OpenAction({ signIn }: { signIn: SignIn }) {
  if (!signIn.unopened) return <OpenLink address={signIn.address} onOpen={() => signIn.go("paste")} />;
  return (
    <Button type="button" onClick={() => void signIn.renew()}>
      Try again
    </Button>
  );
}

/** Open sign-in again, or Try again when the fresh sign-in could not start. */
function ReopenAction({ signIn }: { signIn: SignIn }) {
  if (!signIn.unopened) return <OpenLink address={signIn.address} secondary />;
  return (
    <Button type="button" variant="secondary" onClick={() => void signIn.renew()}>
      Try again
    </Button>
  );
}

function Paste({ signIn, error }: { signIn: SignIn; error?: string | null }) {
  const [pasted, setPasted] = useState("");
  const { failure } = signIn;
  const limited = failure?.code === "usage_limit";
  return (
    <form
      className="ai-panel"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        if (pasted.trim()) void signIn.finish(pasted);
      }}
    >
      <p className="ai-eyebrow">Signing in / Nothing saved yet</p>
      <h3>Finish signing in at ChatGPT</h3>
      <p className="quiet">Server connection · every profile can use it</p>
      <p>After you approve Prism3D, your browser opens a page that doesn’t load. Copy its address and paste it here.</p>
      {failure ? <Banner>{failure.message}</Banner> : null}
      {signIn.unopened ? <Banner>{signIn.unopened}</Banner> : null}
      {error ? <Banner>{error}</Banner> : null}
      <Field
        label="Address of the page that didn’t load"
        value={pasted}
        placeholder="http://127.0.0.1:1455/auth/callback?code=…"
        autoComplete="off"
        spellCheck={false}
        onChange={(event) => {
          setPasted(event.target.value);
          signIn.edited();
        }}
      />
      <div className="actions">
        {limited ? (
          <a className="ai-link-button" href={manageUsage} target="_blank" rel="noreferrer">
            Manage usage ↗
          </a>
        ) : (
          <Button type="submit" disabled={!pasted.trim()}>
            Finish sign-in
          </Button>
        )}
        <ReopenAction signIn={signIn} />
        <Button type="button" variant="secondary" onClick={() => signIn.go("open")}>
          Cancel
        </Button>
      </div>
    </form>
  );
}

function Finishing({ onCancel }: { onCancel: () => void }) {
  return (
    <div className="ai-panel">
      <p className="ai-eyebrow">Signing in / Nothing saved yet</p>
      <h3 role="status">Signing in to ChatGPT…</h3>
      <p className="quiet">Server connection</p>
      <p>Prism3D is finishing the sign-in with the address you pasted. Nothing is saved yet.</p>
      <div className="actions">
        <Button type="button" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </div>
  );
}
