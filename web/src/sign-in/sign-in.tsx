import { type FormEvent, useEffect, useState } from "react";
import { projectDestination } from "../projects/paths";
import { Banner } from "../ui";
import { Elsewhere } from "./elsewhere";
import {
  elsewhere,
  joinError,
  noPasskeys,
  type SignInChoices,
  safeNext,
  shouldSkipSignIn,
  signInError,
  signInStart,
} from "./flow";
import { addPasskey, joinWithPasskey, type PasskeyResult, signInWithPasskey } from "./passkey";
import "./sign-in.css";

export function SignIn() {
  const params = new URLSearchParams(window.location.search);
  const next = safeNext(params.get("next"));
  const queryError = params.get("error");
  const error = signInError(queryError);
  const stay = params.has("stay");
  const [choices, setChoices] = useState<SignInChoices | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let stop = false;
    void readChoices().then((body) => {
      if (stop) return;
      if (!body) return setFailed(true);
      if (shouldSkipSignIn(body, queryError, stay)) {
        window.location.assign(signInStart(body.providers[0].id, next));
        return;
      }
      setChoices(body);
    });
    return () => {
      stop = true;
    };
  }, [queryError, next, stay]);

  return <SignInCard choices={choices} error={error} joining={joinError(queryError)} failed={failed} next={next} />;
}

/** The ways to sign in and whether setup is due, or `null` when they could not be read. */
async function readChoices(): Promise<SignInChoices | null> {
  try {
    const response = await fetch("/api/sign-in", { credentials: "same-origin" });
    return response.ok ? ((await response.json()) as SignInChoices) : null;
  } catch {
    return null;
  }
}

export function SignInCard({
  choices,
  error,
  joining,
  failed,
  next,
}: {
  choices: SignInChoices | null;
  error: string | null;
  joining: boolean;
  failed: boolean;
  next: string;
}) {
  const setup = choices?.setup ?? false;
  const passkeys = choices?.passkeys ?? true;
  const there = elsewhere(choices?.address, window.location);
  if (there) return <Elsewhere there={there} />;
  return (
    <div className="gate">
      <main className="gate-card">
        <Intro setup={setup} passkeys={passkeys} />
        <DestinationNotice next={next} />
        {error ? <Banner>{error}</Banner> : null}
        {failed ? <Banner>The ways to sign in could not be read.</Banner> : null}
        {choices ? <Choices choices={choices} joining={joining} next={next} /> : null}
      </main>
    </div>
  );
}

function DestinationNotice({ next }: { next: string }) {
  const destination = projectDestination(next);
  if (!destination) return null;
  return (
    <p>
      {destination} requires sign-in, even when the rest of the workshop is open. <a href="/">Back to workshop</a>
    </p>
  );
}

function Intro({ setup, passkeys }: { setup: boolean; passkeys: boolean }) {
  const how = passkeys ? "make a passkey on this device" : "sign in with an account you have";
  return (
    <>
      <p className="brand-name">Prism3D</p>
      <h1>{setup ? "Set up this workshop" : "Sign in"}</h1>
      <p>
        {setup
          ? `Enter the setup code printed in the server's log, choose the name people here will see, and ${how}. This first profile becomes the workshop Admin.`
          : `Use ${passkeys ? "a passkey or " : ""}an account this workshop already accepts. Prism3D does not keep a password.`}
      </p>
    </>
  );
}

/** While setup is due, only the setup form: anyone without a profile could only be refused. */
function Choices({ choices, joining, next }: { choices: SignInChoices; joining: boolean; next: string }) {
  const { passkeys, providers, setup } = choices;
  const why = passkeys ? null : <p className="no-passkeys">{noPasskeys}</p>;
  if (!passkeys && providers.length === 0) return why;
  if (setup)
    return (
      <>
        {why}
        <JoinForm choices={choices} next={next} />
      </>
    );
  return (
    <>
      {why}
      <div className="continues">
        {passkeys ? <PasskeySignIn next={next} /> : null}
        {providers.map((provider) => (
          <a key={provider.id} className="continue" href={signInStart(provider.id, next)}>
            Continue with {provider.name}
          </a>
        ))}
      </div>
      <details className="join" open={joining}>
        <summary>Have an invite code?</summary>
        <JoinForm choices={choices} next={next} />
      </details>
      {passkeys ? (
        <details className="join">
          <summary>Adding a device?</summary>
          <AddForm next={next} />
        </details>
      ) : null}
    </>
  );
}

/** Runs a passkey ceremony once at a time, then goes on to `next` or shows why it stopped. */
function useCeremony(next: string) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function run(ceremony: () => Promise<PasskeyResult>) {
    if (busy) return;
    setBusy(true);
    setError(null);
    const result = await ceremony().catch((): PasskeyResult => ({ kind: "refused", error: "unavailable" }));
    if (result.kind === "signed-in") {
      // `next` is already a path on this site (safeNext); fixing the origin in front keeps it here.
      window.location.assign(`${window.location.origin}${next}`);
      return;
    }
    setError(signInError(result.error) ?? signInError("unavailable"));
    setBusy(false);
  }
  return { busy, error, run };
}

function PasskeySignIn({ next }: { next: string }) {
  const { busy, error, run } = useCeremony(next);
  return (
    <>
      {error ? <Banner>{error}</Banner> : null}
      <button
        type="button"
        className="continue primary"
        disabled={busy}
        onClick={() => void run(() => signInWithPasskey())}
      >
        Sign in with a passkey
      </button>
    </>
  );
}

/** A code and a chosen name, then a passkey made here or a provider's sign-in. */
function JoinForm({ choices, next }: { choices: SignInChoices; next: string }) {
  const { busy, error, run } = useCeremony(next);
  const verb = choices.setup ? "Set up" : "Join";
  function submit(event: FormEvent<HTMLFormElement>) {
    const submitter = (event.nativeEvent as SubmitEvent).submitter;
    if (!(submitter instanceof HTMLElement) || submitter.dataset.passkey === undefined) return;
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    void run(() => joinWithPasskey(String(form.get("code") ?? ""), String(form.get("name") ?? "")));
  }
  return (
    <form className="join-form" method="post" action="/login/join" onSubmit={submit}>
      {error ? <Banner>{error}</Banner> : null}
      <input type="hidden" name="next" value={next} />
      <label>
        {choices.setup ? "Setup code" : "Invite code"}
        <input name="code" required autoComplete="off" spellCheck={false} placeholder="XXXX-XXXX-XXXX" />
      </label>
      <label>
        Your name
        <input name="name" required maxLength={60} autoComplete="nickname" />
      </label>
      <div className="continues">
        {choices.passkeys ? (
          <button type="submit" className="continue primary" data-passkey="" disabled={busy}>
            {verb} with a passkey
          </button>
        ) : null}
        {choices.providers.map((provider) => (
          <button key={provider.id} type="submit" className="continue" name="provider" value={provider.id}>
            {verb} with {provider.name}
          </button>
        ))}
      </div>
    </form>
  );
}

/** A code from "Add a device" or a recovery code, then a passkey made here for that profile. */
function AddForm({ next }: { next: string }) {
  const { busy, error, run } = useCeremony(next);
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const code = String(new FormData(event.currentTarget).get("code") ?? "");
    void run(() => addPasskey(code));
  }
  return (
    <form className="join-form" onSubmit={submit}>
      {error ? <Banner>{error}</Banner> : null}
      <p>
        Enter your Add a device code or your saved personal recovery code. Recovery replaces your old passkeys and signs
        out your other sessions.
      </p>
      <label>
        Device or recovery code
        <input name="code" required autoComplete="off" spellCheck={false} placeholder="XXXX-XXXX-XXXX" />
      </label>
      <div className="continues">
        <button type="submit" className="continue primary" disabled={busy}>
          Add a passkey
        </button>
      </div>
    </form>
  );
}
