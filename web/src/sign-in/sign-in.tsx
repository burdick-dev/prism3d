import { useEffect, useState } from "react";
import { Banner } from "../ui";
import { type SignInChoice, shouldSkipSignIn, signInError, signInStart } from "./flow";

export function SignIn() {
  const params = new URLSearchParams(window.location.search);
  const next = params.get("next") ?? "/";
  const queryError = params.get("error");
  const error = signInError(queryError);
  const stay = params.has("stay");
  const [providers, setProviders] = useState<SignInChoice[] | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let stop = false;
    void readChoices().then((body) => {
      if (stop) return;
      if (!body) return setFailed(true);
      if (shouldSkipSignIn(body.length, queryError, stay)) {
        window.location.assign(signInStart(body[0].id, next));
        return;
      }
      setProviders(body);
    });
    return () => {
      stop = true;
    };
  }, [queryError, next, stay]);

  return <SignInCard providers={providers} error={error} failed={failed} next={next} />;
}

/** The enabled providers, or `null` when they could not be read. */
async function readChoices(): Promise<SignInChoice[] | null> {
  try {
    const response = await fetch("/api/sign-in", { credentials: "same-origin" });
    return response.ok ? ((await response.json()) as SignInChoice[]) : null;
  } catch {
    return null;
  }
}

export function SignInCard({
  providers,
  error,
  failed,
  next,
}: {
  providers: SignInChoice[] | null;
  error: string | null;
  failed: boolean;
  next: string;
}) {
  return (
    <div className="gate">
      <main className="gate-card">
        <p className="brand-name">Prism3D</p>
        <h1>Sign in</h1>
        <p>
          Use an account this workshop already accepts. Prism3D does not keep a password. A new account is created at
          that provider.
        </p>
        {error ? <Banner>{error}</Banner> : null}
        {failed ? <Banner>The sign-in providers could not be read.</Banner> : null}
        {providers?.length === 0 ? <p>No identity providers are enabled.</p> : null}
        <div className="continues">
          {providers?.map((provider) => (
            <a key={provider.id} className="continue" href={signInStart(provider.id, next)}>
              Continue with {provider.name}
            </a>
          ))}
        </div>
      </main>
    </div>
  );
}
