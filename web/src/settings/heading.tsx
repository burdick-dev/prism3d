import type { ReactNode } from "react";

type Scope = "Workshop" | "This browser" | "Your profile";

export function ScopeBadge({ scope }: { scope: Scope }) {
  return <span className="settings-scope">{scope}</span>;
}

export function SettingsHeading({
  title,
  scope,
  id,
  children,
}: {
  title: string;
  /** Left out where the card has no settings to scope yet, as before sign-in. */
  scope?: Scope | undefined;
  id?: string;
  children?: ReactNode;
}) {
  return (
    <header className="section-head">
      <div className="settings-heading-row">
        <h2 id={id}>{title}</h2>
        {scope ? <ScopeBadge scope={scope} /> : null}
      </div>
      {children ? <p>{children}</p> : null}
    </header>
  );
}
