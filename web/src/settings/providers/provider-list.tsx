import { Banner, Button, PageHeader } from "../../ui";
import { protocolLabel, turnOffLocked, type Provider } from "./providers";

export function ProviderList({
  providers,
  notice,
  error,
  onAdd,
  onToggle,
}: {
  providers: Provider[] | null;
  notice: string | null;
  error: string | null;
  onAdd: () => void;
  onToggle: (provider: Provider) => void;
}) {
  return (
    <section>
      <PageHeader title="Settings" action={<Button type="button" onClick={onAdd}>Add provider</Button>} />
      <div className="section-head">
        <h2>Sign-in</h2>
        <p>Providers a person can use. A saved client secret is not shown again.</p>
      </div>
      {error ? <Banner>{error}</Banner> : null}
      {notice ? <Banner>{notice}</Banner> : null}
      <div className="providers">
        {providers?.map((provider) => {
          const locked = turnOffLocked(providers, provider.id);
          return (
            <article key={provider.id} className="provider">
              <div>
                <p className="provider-name">{provider.name}</p>
                <p>
                  {protocolLabel(provider.protocol)}
                  {locked ? " · The last provider stays on" : ""}
                </p>
              </div>
              <button
                type="button"
                className="switch"
                role="switch"
                aria-checked={provider.enabled}
                aria-label={`${provider.enabled ? "Turn off" : "Turn on"} ${provider.name}`}
                disabled={locked}
                onClick={() => onToggle(provider)}
              />
            </article>
          );
        })}
      </div>
    </section>
  );
}
