import { useEffect, useState } from "react";
import { loginPath } from "../../sign-in/flow";
import { Banner, PageHeader } from "../../ui";
import {
  httpsGuide,
  needPasskeys,
  type Provider,
  protocolLabel,
  requireText,
  type ToggleResult,
  toggleResult,
  unchanged,
  unread,
} from "./sign-in";
import "./sign-in.css";

type Read = { required: boolean; passkeys: boolean; providers: Provider[] };

const signIn = () => window.location.assign(loginPath("/settings"));

/**
 * Whether sign-in is required, and the providers the deployment lists, which are shown but never
 * edited here (ADR 0004). Where browsers offer no passkeys, sign-in cannot be turned on, and the
 * section says why.
 */
export function SignInSettings() {
  const [read, setRead] = useState<Read | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    void readSettings().then((answer) => {
      if (!active) return;
      if (answer === "signed-out") signIn();
      else if (answer === null) setNotice(unread);
      else setRead(answer);
    });
    return () => {
      active = false;
    };
  }, []);

  async function toggle(current: Read) {
    setBusy(true);
    setNotice(null);
    const result = await savePolicy(!current.required);
    setBusy(false);
    if (result.kind === "unauthorized") signIn();
    else if (result.kind === "saved") setRead({ ...current, required: !current.required });
    else setNotice(result.kind === "conflict" ? needPasskeys : unchanged);
  }

  return (
    <section>
      <PageHeader title="Settings" />
      <div className="section-head">
        <h2>Sign-in</h2>
        <p>
          Require sign-in to keep the workshop to people with a profile. Providers come from the deployment's
          configuration; there is nothing to save here.
        </p>
      </div>
      {notice ? <Banner>{notice}</Banner> : null}
      {read ? (
        <div className="providers">
          <RequireRow read={read} busy={busy} onToggle={() => void toggle(read)} />
          {read.providers.map((provider) => (
            <article key={provider.id} className="provider">
              <div>
                <p className="provider-name">{provider.name}</p>
                <p>{protocolLabel(provider.protocol)} · from the deployment's configuration</p>
              </div>
            </article>
          ))}
          <a className="guide-link" href={httpsGuide}>
            Give the workshop an https address →
          </a>
        </div>
      ) : null}
    </section>
  );
}

/** The Require sign-in switch, which cannot be turned on where browsers offer no passkeys. */
function RequireRow({ read, busy, onToggle }: { read: Read; busy: boolean; onToggle: () => void }) {
  return (
    <article className="provider">
      <div>
        <p className="provider-name">Require sign-in</p>
        <p>{requireText(read)}</p>
      </div>
      <button
        type="button"
        className="switch"
        role="switch"
        aria-checked={read.required}
        aria-label="Require sign-in"
        disabled={busy || (!read.required && !read.passkeys)}
        onClick={onToggle}
      />
    </article>
  );
}

/** The policy, the providers and whether passkeys are offered here; null when any cannot be read. */
async function readSettings(): Promise<Read | "signed-out" | null> {
  try {
    const responses = await Promise.all(
      ["/api/sign-in-policy", "/api/identity-providers", "/api/sign-in"].map((path) =>
        fetch(path, { credentials: "same-origin" }),
      ),
    );
    if (responses.some((response) => response.status === 401)) return "signed-out";
    if (responses.some((response) => !response.ok)) return null;
    const [policy, providers, choices] = await Promise.all(responses.map((response) => response.json()));
    return { required: policy.required, passkeys: choices.passkeys, providers };
  } catch {
    return null;
  }
}

/** Saves whether sign-in is required. */
function savePolicy(required: boolean): Promise<ToggleResult> {
  return fetch("/api/sign-in-policy", {
    method: "POST",
    headers: { Accept: "application/json", "Content-Type": "application/json" },
    body: JSON.stringify({ required }),
    credentials: "same-origin",
  }).then(
    (response) => toggleResult(response.status),
    () => toggleResult(null),
  );
}
