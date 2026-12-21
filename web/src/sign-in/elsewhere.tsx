import { useStandaloneFilament } from "../filament/host";

/** A page opened away from the workshop's address, where neither passkeys nor providers work. */
export function Elsewhere({ there }: { there: string }) {
  const standalone = useStandaloneFilament();
  const address = new URL(there).host;
  return (
    <div className="gate">
      <main className="gate-card">
        <p className="brand-name">{standalone ? "Filament by Prism3D" : "Prism3D"}</p>
        <h1>
          Open {standalone ? "Filament" : "the workshop"} at {address}
        </h1>
        <p>
          {standalone ? "Filament" : "This workshop"} signs people in at {address}, and a passkey made there works only
          there. This page was opened at {window.location.host}.
        </p>
        <div className="continues">
          <a className="continue primary" href={there}>
            Go to {address}
          </a>
        </div>
      </main>
    </div>
  );
}
