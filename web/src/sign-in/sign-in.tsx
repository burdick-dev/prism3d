import { useEffect, useState } from "react";
import { Banner } from "../ui";
import { joinError, type SignInChoice, type SignInChoices, shouldSkipSignIn, signInError, signInStart } from "./flow";
import "./sign-in.css";

export function SignIn() {
  const params = new URLSearchParams(window.location.search);
  const next = params.get("next") ?? "/";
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

/** The enabled providers and whether setup is due, or `null` when they could not be read. */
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
  const providers = choices?.providers ?? null;
  const setup = choices?.setup ?? false;
  return (
    <div className="gate">
      <main className="gate-card">
        <Intro setup={setup} />
        {error ? <Banner>{error}</Banner> : null}
        {failed ? <Banner>The sign-in providers could not be read.</Banner> : null}
        {providers ? <Choices providers={providers} setup={setup} joining={joining} next={next} /> : null}
      </main>
    </div>
  );
}

function Intro({ setup }: { setup: boolean }) {
  return (
    <>
      <p className="brand-name">Prism3D</p>
      <h1>{setup ? "Set up this workshop" : "Sign in"}</h1>
      <p>
        {setup
          ? "Enter the setup code printed in the server's log, choose the name people here will see, and sign in with an account you have. Prism3D does not keep a password."
          : "Use an account this workshop already accepts. Prism3D does not keep a password."}
      </p>
    </>
  );
}

/** While setup is due, only the setup form: an account with no profile could only be refused. */
function Choices({
  providers,
  setup,
  joining,
  next,
}: {
  providers: SignInChoice[];
  setup: boolean;
  joining: boolean;
  next: string;
}) {
  if (providers.length === 0) return <p>No identity providers are enabled.</p>;
  if (setup) return <JoinForm providers={providers} next={next} setup />;
  return (
    <>
      <div className="continues">
        {providers.map((provider) => (
          <a key={provider.id} className="continue" href={signInStart(provider.id, next)}>
            Continue with {provider.name}
          </a>
        ))}
      </div>
      <details className="join" open={joining}>
        <summary>Have an invite code?</summary>
        <JoinForm providers={providers} next={next} setup={false} />
      </details>
    </>
  );
}

/** A code and a chosen name, sent with the provider whose button was pressed. */
function JoinForm({ providers, next, setup }: { providers: SignInChoice[]; next: string; setup: boolean }) {
  return (
    <form className="join-form" method="post" action="/login/join">
      <input type="hidden" name="next" value={next} />
      <label>
        {setup ? "Setup code" : "Invite code"}
        <input name="code" required autoComplete="off" spellCheck={false} placeholder="XXXX-XXXX-XXXX" />
      </label>
      <label>
        Your name
        <input name="name" required maxLength={60} autoComplete="nickname" />
      </label>
      <div className="continues">
        {providers.map((provider) => (
          <button key={provider.id} type="submit" className="continue" name="provider" value={provider.id}>
            {setup ? "Set up" : "Join"} with {provider.name}
          </button>
        ))}
      </div>
    </form>
  );
}
