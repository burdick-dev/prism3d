import { useStandaloneFilament } from "../../filament/host";
import { Banner } from "../../ui";
import { SettingsHeading } from "../heading";
import type { Read } from "./requests";
import { httpsGuide, type Provider, protocolLabel, requireText } from "./sign-in";
import "./sign-in.css";
import { type SignInPolicy, useSignInSettings } from "./state";

/**
 * Whether sign-in is required, and the providers the deployment lists, which are shown but never
 * edited here (ADR 0004). Where browsers offer no passkeys, sign-in cannot be turned on, and the
 * section says why.
 */
export function SignInSettings({ onPolicy }: { onPolicy?: ((policy: SignInPolicy) => void) | undefined }) {
  const standalone = useStandaloneFilament();
  const { read, notice, busy, toggle } = useSignInSettings(onPolicy);
  return (
    <section className="settings-card sign-in-settings">
      <SettingsHeading title="Sign-in" scope="Workshop">
        {standalone
          ? "With sign-in off, anyone who can reach Filament can view inventory. Guests cannot change stock."
          : "With sign-in off, anyone who can reach this workshop can view printers, cameras, history and filament inventory. Guests cannot operate equipment or change stock."}
      </SettingsHeading>
      {notice ? <Banner>{notice}</Banner> : null}
      {read ? <Rows read={read} busy={busy} onToggle={() => void toggle(read)} /> : null}
    </section>
  );
}

function Rows({ read, busy, onToggle }: { read: Read; busy: boolean; onToggle: () => void }) {
  const standalone = useStandaloneFilament();
  return (
    <div className="providers">
      <RequireRow read={read} busy={busy} onToggle={onToggle} />
      {read.providers.map((provider) => (
        <ProviderRow key={provider.id} provider={provider} />
      ))}
      <a
        className="guide-link"
        href={
          standalone
            ? "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/filament-standalone.md"
            : httpsGuide
        }
      >
        {standalone ? "Give Filament an HTTPS address →" : "Give the workshop an https address →"}
      </a>
    </div>
  );
}

/** A provider the deployment lists, with nothing to change. */
function ProviderRow({ provider }: { provider: Provider }) {
  return (
    <article className="provider">
      <div>
        <p className="provider-name">{provider.name}</p>
        <p>{protocolLabel(provider.protocol)} · from the deployment's configuration</p>
      </div>
    </article>
  );
}

/** The Require sign-in switch, which cannot be turned on where browsers offer no passkeys. */
function RequireRow({ read, busy, onToggle }: { read: Read; busy: boolean; onToggle: () => void }) {
  const standalone = useStandaloneFilament();
  return (
    <article className="provider">
      <div>
        <p className="provider-name">Require sign-in</p>
        <p>{requireText(read, standalone)}</p>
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
