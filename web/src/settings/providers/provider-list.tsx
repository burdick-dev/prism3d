import { Banner, Button, PageHeader } from "../../ui";
import { type Provider, protocolLabel, turnOffLocked } from "./providers";

export function ProviderList({
  providers,
  required,
  notice,
  error,
  busy = false,
  onAdd,
  onRequire,
  onToggle,
}: {
  providers: Provider[] | null;
  required: boolean;
  notice: string | null;
  error: string | null;
  busy?: boolean;
  onAdd: () => void;
  onRequire: () => void;
  onToggle: (provider: Provider) => void;
}) {
  return (
    <section>
      <PageHeader
        title="Settings"
        action={
          <Button type="button" onClick={onAdd}>
            Add provider
          </Button>
        }
      />
      <div className="section-head">
        <h2>Sign-in</h2>
        <p>
          Turn this on to require a passkey or a provider. Providers can be saved while it is off, and a saved secret is
          not shown again.
        </p>
      </div>
      {error ? <Banner>{error}</Banner> : null}
      {notice ? <Banner>{notice}</Banner> : null}
      <div className="providers">
        <article className="provider">
          <div>
            <p className="provider-name">Require sign-in</p>
            <p>The workshop stays open until this is on.</p>
          </div>
          <button
            type="button"
            className="switch"
            role="switch"
            aria-checked={required}
            aria-label="Require sign-in"
            disabled={busy}
            onClick={onRequire}
          />
        </article>
        {providers?.map((provider) => {
          const locked = turnOffLocked(required, providers, provider.id);
          return (
            <article key={provider.id} className="provider">
              <div>
                <p className="provider-name">{provider.name}</p>
                <p>
                  {protocolLabel(provider.protocol)}
                  {locked ? " · Sign-in is required, so this stays on" : ""}
                </p>
              </div>
              <button
                type="button"
                className="switch"
                role="switch"
                aria-checked={provider.enabled}
                aria-label={provider.name}
                disabled={locked || busy}
                onClick={() => onToggle(provider)}
              />
            </article>
          );
        })}
      </div>
    </section>
  );
}
