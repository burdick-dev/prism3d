/** A page opened away from the workshop's address, where neither passkeys nor providers work. */
export function Elsewhere({ there }: { there: string }) {
  const address = new URL(there).host;
  return (
    <div className="gate">
      <main className="gate-card">
        <p className="brand-name">Prism3D</p>
        <h1>Open the workshop at {address}</h1>
        <p>
          This workshop signs people in at {address}, and a passkey made there works only there. This page was opened at{" "}
          {window.location.host}.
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
