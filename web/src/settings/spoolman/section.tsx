import { useCallback, useEffect, useState } from "react";
import { useHomeAssistantApp, useStandaloneFilament } from "../../filament/host";
import { Banner, Button } from "../../ui";
import { ConfirmChange } from "../address-list/confirm";
import { Entries } from "../address-list/entries";
import { AddForm } from "../address-list/form";
import { Copyable } from "../api-clients/shown";
import { useSectionAvailability } from "../availability";
import { SettingsHeading } from "../heading";
import { useWrite } from "../people/state";
import { changedEvent } from "../tailscale/connection";
import { type Address, type AddressRow, addressLine, addressRows, empty, hint, serverAddress } from "./addresses";
import { add, load, removeRow, type Screen } from "./requests";
import { useAddressesScreen } from "./state";
import { type Device, readDevices } from "./tailnet";
import { TailnetPicker } from "./tailnet-picker";
import "../api-clients/api-clients.css";

type Write = ReturnType<typeof useWrite>["write"];

function SpoolmanHeading() {
  return (
    <SettingsHeading title="Spoolman-compatible API" scope="Workshop">
      {useStandaloneFilament()
        ? "For Moonraker, OctoPrint and other tools that expect a Spoolman server. Anyone at an allowed address can change inventory. Allow specific hosts, not an entire network."
        : "Moonraker, OctoPrint and Home Assistant can use your spools as if this were a Spoolman server. They can't sign in, so only the addresses listed here can reach it, and a browser never can."}
    </SettingsHeading>
  );
}

/**
 * Who may reach the Spoolman-compatible API (ADR 0014): the addresses listed here, which anyone who
 * can change settings adds and removes, typed in or picked from the tailnet (ADR 0025). It works
 * whether or not the workshop requires sign-in.
 */
export function SpoolmanAccess() {
  const { hidden, addresses, error, notice, setNotice, screen } = useAddressesScreen();
  const { busy, write } = useWrite(() => setNotice(null));
  const { devices, readAgain } = useTailnetDevices(screen);
  const [removing, setRemoving] = useState<AddressRow | null>(null);
  useSectionAvailability("spoolman", hidden);

  if (hidden) return null;
  return (
    <section className="settings-card api-clients spoolman-access">
      <SpoolmanHeading />
      {error ? <Banner>{error}</Banner> : null}
      {notice && !removing ? <Banner>{notice}</Banner> : null}
      <Listing addresses={addresses} busy={busy} onRemove={setRemoving} />
      {addresses ? <Adding devices={devices} busy={busy} write={write} screen={screen} readAgain={readAgain} /> : null}
      {removing ? (
        <ConfirmChange
          title={`Remove ${removing.name}?`}
          confirm="Remove"
          notice={notice}
          busy={busy}
          write={write}
          act={() => removeRow(removing.ids, screen)}
          onClose={() => {
            setRemoving(null);
            setNotice(null);
          }}
        >
          Requests from {removing.network} are refused from now on.{" "}
          {removing.tailnet_device
            ? `The entry stops following ${removing.name}, which can be added from the tailnet again.`
            : "If Moonraker runs there, it stops reporting the filament it uses until the address is added again."}
        </ConfirmChange>
      ) : null}
    </section>
  );
}

/**
 * The tailnet's devices, or null when no Tailscale token is saved: read on mount, and again with the
 * addresses whenever the Tailscale section saves, forgets or reads its token.
 */
function useTailnetDevices(screen: Screen) {
  const ingress = useHomeAssistantApp();
  const [devices, setDevices] = useState<Device[] | null>(null);
  const readAgain = useCallback(async () => setDevices(await readDevices()), []);
  useEffect(() => {
    if (ingress) return;
    void readAgain();
    const changed = () => {
      void readAgain();
      void load(screen);
    };
    window.addEventListener(changedEvent, changed);
    return () => window.removeEventListener(changedEvent, changed);
  }, [readAgain, screen, ingress]);
  return { devices, readAgain };
}

/** The server address and the entries, or, before the first, why nothing can reach the API. */
function Listing({
  addresses,
  busy,
  onRemove,
}: {
  addresses: Address[] | null;
  busy: boolean;
  onRemove: (row: AddressRow) => void;
}) {
  const standalone = useStandaloneFilament();
  const ingress = useHomeAssistantApp();
  const [said, setSaid] = useState("");
  if (!addresses) return null;
  if (!addresses.length) return <p className="hint">{standalone ? "No addresses allowed" : empty}</p>;
  return (
    <>
      {ingress ? (
        <p>Use the Spoolman address configured by your administrator, not the Home Assistant sidebar address.</p>
      ) : (
        <div className="shown-secret">
          <p>Give each program this as its Spoolman server. Moonraker and OctoPrint-Spoolman add /api themselves.</p>
          <Copyable label="Spoolman server" value={serverAddress(window.location.origin)} onCopied={setSaid} />
          <p className="hint" aria-live="polite">
            {said}
          </p>
        </div>
      )}
      <Entries entries={addressRows(addresses)} line={addressLine} busy={busy} onRemove={onRemove} />
    </>
  );
}

/** The form or the tailnet's devices while one is open; otherwise the buttons that open them. */
function Adding({
  devices,
  busy,
  write,
  screen,
  readAgain,
}: {
  /** Null when no Tailscale token is saved, so there is nothing to pick from. */
  devices: Device[] | null;
  busy: boolean;
  write: Write;
  screen: Screen;
  readAgain: () => Promise<void>;
}) {
  const standalone = useStandaloneFilament();
  const [adding, setAdding] = useState<"address" | "tailnet" | null>(null);
  const close = () => setAdding(null);
  if (adding === "address") {
    return (
      <AddForm
        hint={standalone ? "Enter the address of the device that needs access, such as 192.168.1.42." : hint}
        busy={busy}
        onAdd={(network, name) => write(() => add(network, name, screen))}
        onCancel={close}
      />
    );
  }
  if (adding === "tailnet" && devices) {
    return (
      <TailnetPicker devices={devices} busy={busy} write={write} screen={screen} onAdded={readAgain} onDone={close} />
    );
  }
  return (
    <div className="actions">
      <Button type="button" disabled={busy} onClick={() => setAdding("address")}>
        Add an address
      </Button>
      {devices ? (
        <Button type="button" variant="secondary" disabled={busy} onClick={() => setAdding("tailnet")}>
          Add from tailnet
        </Button>
      ) : null}
    </div>
  );
}
