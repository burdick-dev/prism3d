import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import { type Client, clientLine, scopeLine, signInFirst } from "./clients";
import { RegisterForm } from "./form";
import { register, revoke } from "./requests";
import { ShownSecret } from "./shown";
import { useClientsScreen } from "./state";
import "./api-clients.css";

/** The public filament API's clients (ADR 0021): registered here by a signed-in person, and revocable by anyone. */
export function ApiClients() {
  const { hidden, clients, closed, error, notice, setNotice, registered, setRegistered, screen } = useClientsScreen();
  const [busy, setBusy] = useState(false);
  const [adding, setAdding] = useState(false);
  const [revoking, setRevoking] = useState<Client | null>(null);

  async function write<T>(work: () => Promise<T>): Promise<T | undefined> {
    if (busy) return undefined;
    setBusy(true);
    setNotice(null);
    try {
      return await work();
    } finally {
      setBusy(false);
    }
  }

  if (hidden) return null;
  return (
    <section className="api-clients">
      <div className="section-head">
        <h2>Filament API clients</h2>
        <p>
          Programs such as Home Assistant or a scale reach your spools with a client's id and secret. A client belongs
          to the workshop: anyone here can revoke it.
        </p>
      </div>
      {[error, revoking ? null : notice].map((message) => (message ? <Banner key={message}>{message}</Banner> : null))}
      {closed ? <p className="hint">{signInFirst}</p> : null}
      {clients?.length ? <ClientRows clients={clients} busy={busy} onRevoke={setRevoking} /> : null}
      {registered ? <ShownSecret registered={registered} onDone={() => setRegistered(null)} /> : null}
      {clients && adding ? (
        <RegisterForm
          busy={busy}
          onRegister={async (name, scopes) => Boolean(await write(() => register(name, scopes, screen)))}
          onCancel={() => setAdding(false)}
        />
      ) : null}
      {clients && !adding && !registered ? (
        <div className="actions">
          <Button type="button" disabled={busy} onClick={() => setAdding(true)}>
            Register a client
          </Button>
        </div>
      ) : null}
      {revoking ? (
        <ConfirmDialog
          title={`Revoke ${revoking.name}?`}
          confirm="Revoke"
          busyConfirm="Revoking…"
          notice={notice}
          busy={busy}
          onConfirm={() =>
            void write(async () => {
              if (await revoke(revoking.id, screen)) setRevoking(null);
            })
          }
          onCancel={() => {
            if (busy) return;
            setRevoking(null);
            setNotice(null);
          }}
        >
          It stops working at once: its token ends and it can't get another. To connect it again, register a new client
          and give it the new secret.
        </ConfirmDialog>
      ) : null}
    </section>
  );
}

function ClientRows({
  clients,
  busy,
  onRevoke,
}: {
  clients: Client[];
  busy: boolean;
  onRevoke: (client: Client) => void;
}) {
  return (
    <div className="providers">
      {clients.map((client) => (
        <article key={client.id} className="provider">
          <div>
            <p className="provider-name">{client.name}</p>
            <p className="client-scopes">{scopeLine(client.scopes)}</p>
            <p>{clientLine(client)}</p>
          </div>
          <Button
            type="button"
            variant="secondary"
            disabled={busy}
            aria-label={`Revoke ${client.name}`}
            onClick={() => onRevoke(client)}
          >
            Revoke
          </Button>
        </article>
      ))}
    </div>
  );
}
