import { useEffect, useState } from "react";
import { loginPath } from "../../sign-in/flow";
import { Banner, PageHeader } from "../../ui";
import {
  httpsGuide,
  isOff,
  isOn,
  needPasskeys,
  type Provider,
  protocolLabel,
  toggleResult,
  unchanged,
  unread,
} from "./sign-in";
import "./sign-in.css";

type Read = { required: boolean; passkeys: boolean; providers: Provider[] };

/**
 * Whether sign-in is required, and the providers the deployment lists, which are shown but never
 * edited here (ADR 0004). Where browsers offer no passkeys, sign-in cannot be turned on, and the
 * section says why.
 */
export function SignInSettings() {
  const [read, setRead] = useState<Read | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    void readSettings()
      .then((answer) => {
        if (!active) return;
        if (answer === "signed-out") window.location.assign(loginPath("/settings"));
        else if (answer === null) setError(unread);
        else setRead(answer);
      })
      .catch(() => {
        if (active) setError(unread);
      });
    return () => {
      active = false;
    };
  }, []);

  async function toggle(current: Read) {
    setBusy(true);
    setNotice(null);
    const result = await fetch("/api/sign-in-policy", {
      method: "POST",
      headers: { Accept: "application/json", "Content-Type": "application/json" },
      body: JSON.stringify({ required: !current.required }),
      credentials: "same-origin",
    }).then(
      (response) => toggleResult(response.status),
      () => toggleResult(null),
    );
    setBusy(false);
    if (result.kind === "unauthorized") window.location.assign(loginPath("/settings"));
    else if (result.kind === "conflict") setNotice(needPasskeys);
    else if (result.kind === "failed") setNotice(unchanged);
    else setRead({ ...current, required: !current.required });
  }

  const cannotTurnOn = read !== null && !read.required && !read.passkeys;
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
      {error ? <Banner>{error}</Banner> : null}
      {notice ? <Banner>{notice}</Banner> : null}
      {read ? (
        <div className="providers">
          <article className="provider">
            <div>
              <p className="provider-name">Require sign-in</p>
              <p>{cannotTurnOn ? needPasskeys : read.required ? isOn : isOff}</p>
            </div>
            <button
              type="button"
              className="switch"
              role="switch"
              aria-checked={read.required}
              aria-label="Require sign-in"
              disabled={busy || cannotTurnOn}
              onClick={() => void toggle(read)}
            />
          </article>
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

/** The policy, the providers and whether passkeys are offered here; null when any cannot be read. */
async function readSettings(): Promise<Read | "signed-out" | null> {
  const responses = await Promise.all(
    ["/api/sign-in-policy", "/api/identity-providers", "/api/sign-in"].map((path) =>
      fetch(path, { credentials: "same-origin" }),
    ),
  );
  if (responses.some((response) => response.status === 401)) return "signed-out";
  if (responses.some((response) => !response.ok)) return null;
  const [policy, providers, choices] = await Promise.all(responses.map((response) => response.json()));
  return { required: policy.required, passkeys: choices.passkeys, providers };
}
