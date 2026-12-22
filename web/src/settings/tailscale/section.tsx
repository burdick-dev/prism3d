import { type FormEvent, useEffect, useMemo, useState } from "react";
import { useStandaloneFilament } from "../../filament/host";
import { Banner, Button, Field } from "../../ui";
import { useFilamentSection, useSectionAvailability } from "../availability";
import { useWrite } from "../people/state";
import { askForCredential, type Connection, tailnetLine, tokenCopy, unread } from "./connection";
import { forget, load, type Screen, save } from "./requests";
import "../api-clients/api-clients.css";

type Write = ReturnType<typeof useWrite>["write"];

function useProduct() {
  return useStandaloneFilament() ? "Filament" : "Prism3D";
}

/**
 * The Tailscale token that lets the Spoolman allowlist offer tailnet devices by name (ADR 0025).
 * Prism3D asks Tailscale's API only while one is saved.
 */
export function TailscaleSettings() {
  const product = useProduct();
  const { hidden, connection, error, notice, screen } = useConnectionScreen();
  const { busy, write } = useWrite(() => screen.setNotice(null));
  useSectionAvailability("tailscale", hidden);

  if (hidden) return null;
  return (
    <section className="api-clients tailscale">
      <div className="section-head">
        <h3>Tailscale</h3>
        <p>
          Pick tailnet devices for the Spoolman allowlist by name. {product} reads your tailnet's devices with a
          Tailscale API access token, or an OAuth client, that can read devices, and asks Tailscale's API only while one
          is saved.
        </p>
      </div>
      {[error, notice, connection?.read_failure].filter(Boolean).map((said) => (
        <Banner key={said}>{said}</Banner>
      ))}
      {connection === undefined ? null : <Token connection={connection} busy={busy} write={write} screen={screen} />}
    </section>
  );
}

/** No token, or the saved one; then its form while open, or the button that opens it. */
function Token({
  connection,
  busy,
  write,
  screen,
}: {
  connection: Connection | null;
  busy: boolean;
  write: Write;
  screen: Screen;
}) {
  const [editing, setEditing] = useState(false);
  const { noToken } = tokenCopy(useProduct());
  return (
    <>
      {connection ? (
        <Saved connection={connection} busy={busy} write={write} screen={screen} />
      ) : (
        <p className="hint">{noToken}</p>
      )}
      {editing ? (
        <TokenForm busy={busy} write={write} screen={screen} onClose={() => setEditing(false)} />
      ) : (
        <div className="actions">
          <Button type="button" disabled={busy} onClick={() => setEditing(true)}>
            {connection ? "Replace token" : "Add a token"}
          </Button>
        </div>
      )}
    </>
  );
}

/** What the section shows, read once on mount and kept as requests change it. */
function useConnectionScreen() {
  // Undefined until read; null when no token is saved.
  const [connection, setConnection] = useState<Connection | null | undefined>(undefined);
  const { hidden, hide, error, setError } = useFilamentSection(unread);
  const [notice, setNotice] = useState<string | null>(null);
  const screen = useMemo<Screen>(() => ({ show: setConnection, hide, setError, setNotice }), [hide, setError]);
  useEffect(() => {
    void load(screen);
  }, [screen]);
  return { hidden, connection, error, notice, screen };
}

/** The saved token's tailnet, how many devices it found and when, and the button that forgets it. */
function Saved({
  connection,
  busy,
  write,
  screen,
}: {
  connection: Connection;
  busy: boolean;
  write: Write;
  screen: Screen;
}) {
  const { savedLine } = tokenCopy(useProduct());
  return (
    <div className="shown-secret">
      <p>{savedLine}</p>
      <div className="shown-value">
        <div>
          <p>Tailnet</p>
          <code>{tailnetLine(connection)}</code>
        </div>
        <Button type="button" variant="secondary" disabled={busy} onClick={() => void write(() => forget(screen))}>
          Remove token
        </Button>
      </div>
    </div>
  );
}

/** Adding or replacing the token: the secret, and an OAuth client's id when it is one. */
function TokenForm({
  busy,
  write,
  screen,
  onClose,
}: {
  busy: boolean;
  write: Write;
  screen: Screen;
  onClose: () => void;
}) {
  const [secret, setSecret] = useState("");
  const { hint } = tokenCopy(useProduct());
  const [clientId, setClientId] = useState("");
  /** Why the form was not saved; `code` names it beside the words shown. */
  const [problem, setProblem] = useState<{ code: "no_credential" | "not_saved"; message: string } | null>(null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!secret.trim()) return setProblem({ code: "no_credential", message: askForCredential });
    setProblem(null);
    const refused = await write(() => save(secret.trim(), clientId.trim(), screen));
    if (refused === null) onClose();
    else if (refused) setProblem({ code: "not_saved", message: refused });
  }

  return (
    <form className="add-address" onSubmit={(event) => void submit(event)}>
      <div className="register-fields">
        <Field
          label="Access token or OAuth client secret"
          type="password"
          value={secret}
          autoComplete="off"
          spellCheck={false}
          onChange={(event) => setSecret(event.target.value)}
        />
        <Field
          label="OAuth client ID, only for an OAuth client"
          value={clientId}
          autoComplete="off"
          spellCheck={false}
          onChange={(event) => setClientId(event.target.value)}
        />
        <p className="hint">{hint}</p>
      </div>
      {problem ? <Banner code={problem.code}>{problem.message}</Banner> : null}
      <div className="actions">
        <Button type="submit" disabled={busy}>
          Save
        </Button>
        <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
