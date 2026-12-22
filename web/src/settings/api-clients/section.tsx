import { type ReactNode, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { useHomeAssistantApp, useStandaloneFilament } from "../../filament/host";
import { Banner, Button } from "../../ui";
import { useSectionAvailability } from "../availability";
import { SettingsHeading } from "../heading";
import { useWrite } from "../people/state";
import type { SignInPolicy } from "../sign-in/state";
import { type Client, clientLine, scopeLine, signInFirst, unread } from "./clients";
import { RegisterForm } from "./form";
import { register, revoke, type Screen } from "./requests";
import { ShownSecret } from "./shown";
import { useClientsScreen } from "./state";
import "./api-clients.css";

type Write = ReturnType<typeof useWrite>["write"];

/** Standalone shares the policy from General; only load clients when management is allowed. */
export function ApiClients({ policy }: { policy?: SignInPolicy | undefined }) {
  if (!policy || policy === "required") return <ManagedClients />;
  return (
    <ClientCard>
      {policy === "open" && <SignInFirst />}
      {policy === "unavailable" && <Banner>Could not check whether sign-in is required. Reload to try again.</Banner>}
      {policy === "loading" && <p role="status">Checking sign-in settings…</p>}
    </ClientCard>
  );
}

function ClientCard({ children }: { children: ReactNode }) {
  const standalone = useStandaloneFilament();
  return (
    <section className="settings-card api-clients">
      <SettingsHeading title="Filament API clients" scope="Workshop">
        {standalone
          ? "Give each integration its own credentials and only the permissions it needs."
          : "Programs such as Home Assistant or a scale reach your spools with a client's id and secret. A client belongs to the workshop: anyone here can revoke it."}
      </SettingsHeading>
      {children}
    </section>
  );
}

function SignInFirst() {
  const standalone = useStandaloneFilament();
  if (useHomeAssistantApp()) return <Banner>{unread}</Banner>;
  return (
    <p className="hint">
      {standalone
        ? "API clients need sign-in. Turn on Require sign-in in Settings → General, then register clients here."
        : signInFirst}
    </p>
  );
}

function ManagedClients() {
  const { hidden, clients, closed, error, notice, setNotice, registered, setRegistered, screen } = useClientsScreen();
  const { busy, write } = useWrite(() => setNotice(null));
  const [adding, setAdding] = useState(false);
  const [revoking, setRevoking] = useState<Client | null>(null);
  useSectionAvailability("clients", hidden);

  if (hidden) return null;
  return (
    <ClientCard>
      {/* The dialog shows its own notice while it is open. */}
      <Notices messages={[error, revoking ? null : notice]} />
      <Listing clients={clients} closed={closed} busy={busy} onRevoke={setRevoking} />
      <ShownSecret key={registered?.id} registered={registered} onDone={() => setRegistered(null)} />
      <Registering
        open={clients !== null}
        adding={adding}
        setAdding={setAdding}
        hidden={registered !== null}
        busy={busy}
        onRegister={async (name, scopes) => Boolean(await write(() => register(name, scopes, screen)))}
      />
      <RevokeDialog
        client={revoking}
        notice={notice}
        busy={busy}
        write={write}
        screen={screen}
        onClose={() => {
          setRevoking(null);
          setNotice(null);
        }}
      />
    </ClientCard>
  );
}

function Notices({ messages }: { messages: (string | null)[] }) {
  return messages.map((message) => (message ? <Banner key={message}>{message}</Banner> : null));
}

/** The clients, or, while the workshop runs without sign-in, why there are none. */
function Listing({
  clients,
  closed,
  busy,
  onRevoke,
}: {
  clients: Client[] | null;
  closed: boolean;
  busy: boolean;
  onRevoke: (client: Client) => void;
}) {
  if (closed) return <SignInFirst />;
  return clients?.length ? <ClientRows clients={clients} busy={busy} onRevoke={onRevoke} /> : null;
}

/** The form while it is open; otherwise the button that opens it, unless a secret is on screen. */
function Registering({
  open,
  adding,
  setAdding,
  hidden,
  busy,
  onRegister,
}: {
  /** False until the clients are read, and while the workshop runs without sign-in. */
  open: boolean;
  adding: boolean;
  setAdding: (adding: boolean) => void;
  hidden: boolean;
  busy: boolean;
  onRegister: (name: string, scopes: string[]) => Promise<boolean>;
}) {
  if (!open) return null;
  if (adding) return <RegisterForm busy={busy} onRegister={onRegister} onCancel={() => setAdding(false)} />;
  if (hidden) return null;
  return (
    <div className="actions">
      <Button type="button" disabled={busy} onClick={() => setAdding(true)}>
        Register a client
      </Button>
    </div>
  );
}

function RevokeDialog({
  client,
  notice,
  busy,
  write,
  screen,
  onClose,
}: {
  client: Client | null;
  notice: string | null;
  busy: boolean;
  write: Write;
  screen: Screen;
  onClose: () => void;
}) {
  if (!client) return null;
  return (
    <ConfirmDialog
      title={`Revoke ${client.name}?`}
      confirm="Revoke"
      busyConfirm="Revoking…"
      notice={notice}
      busy={busy}
      onConfirm={() =>
        void write(async () => {
          if (await revoke(client.id, screen)) onClose();
        })
      }
      onCancel={() => {
        if (!busy) onClose();
      }}
    >
      It stops working at once: its token ends and it can't get another. To connect it again, register a new client and
      give it the new secret.
    </ConfirmDialog>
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
