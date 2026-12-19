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
  scope: Scope;
  id?: string;
  children?: ReactNode;
}) {
  return (
    <header className="section-head">
      <div className="settings-heading-row">
        <h2 id={id}>{title}</h2>
        <ScopeBadge scope={scope} />
      </div>
      {children ? <p>{children}</p> : null}
    </header>
  );
}
