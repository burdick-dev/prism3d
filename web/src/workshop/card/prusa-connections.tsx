import { createContext, type ReactNode, useContext, useState } from "react";
import type { FleetPrinter } from "../data/fleet-printer";
import type { Printer, PrinterModel } from "../data/printers";
import type { PrusaLink } from "../data/prusa-links";
import { keys, refresh } from "../data/query";
import type { PrusaFleet, PrusaPrinter } from "../data/use-prusa-fleet";
import { AddPrusaLink } from "../forms/add-prusalink";
import { PrusaSettings } from "./prusa-settings";

type Props = {
  links: Map<string, PrusaLink>;
  fleet: PrusaFleet;
  models: PrinterModel[] | null;
  onLinkCloud: (id: string) => void;
  actionsFor: (printer: Printer) => { onEdit?: () => void; onRemove: () => void };
  children: ReactNode;
};

type Dialog = { mode: "local" | "edit" | "remove"; id: string; revision: string };
type Connections = Pick<Props, "links" | "onLinkCloud" | "actionsFor"> & {
  signedIn: boolean;
  show: (printer: PrusaPrinter, mode: Dialog["mode"]) => void;
};

const ConnectionsHere = createContext<Connections | null>(null);

function currentTarget(dialog: Dialog, printers: PrusaPrinter[]) {
  const printer = printers.find((p) => p.id === dialog.id && p.revision === dialog.revision);
  if (dialog.mode === "local" && printer?.can_add_local !== true) return;
  return printer;
}

/** Hold only a binding identifier across source changes. A visit change,
 * revocation or reconsent must dismiss drafts, including the local API key. */
export function PrusaConnections({ links, fleet, models, onLinkCloud, actionsFor, children }: Props) {
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const printer = dialog && currentTarget(dialog, fleet.printers);
  if (dialog && !printer) setDialog(null);
  function show({ id, revision }: PrusaPrinter, mode: Dialog["mode"]) {
    setDialog({ id, revision, mode });
  }
  const close = () => setDialog(null);
  return (
    <ConnectionsHere value={{ links, show, signedIn: fleet.signedIn, onLinkCloud, actionsFor }}>
      {children}
      {printer && dialog?.mode === "local" && (
        <AddPrusaLink
          printer={printer}
          models={models}
          onCancel={close}
          onLinked={() => {
            close();
            void refresh(keys.printers);
            void fleet.reload();
          }}
        />
      )}
      {printer && dialog?.mode !== "local" && (
        <PrusaSettings printer={printer} fleet={fleet} mode={dialog.mode} close={close} show={show} />
      )}
    </ConnectionsHere>
  );
}

export function useConnectionMenu(printer: FleetPrinter) {
  const context = useContext(ConnectionsHere);
  if (!context?.signedIn) return {};
  const link = context.links.get(printer.id);
  if (link) {
    return {
      shared: context.actionsFor(link.local),
      connection: { label: "Manage Prusa Connect", open: () => context.show(link.cloud.snapshot, "edit") },
    };
  }
  if ("snapshot" in printer) {
    return {
      connection: printer.snapshot.can_add_local
        ? { label: "Add local connection", open: () => context.show(printer.snapshot, "local") }
        : undefined,
    };
  }
  if (printer.model.protocol !== "prusalink") return {};
  return { connection: { label: "Link Prusa Connect", open: () => context.onLinkCloud(printer.id) } };
}

export function useLocalMatch(id: string) {
  return useContext(ConnectionsHere)?.links.get(id);
}

export function useWorkshopId() {
  const context = useContext(ConnectionsHere);
  return (id: string) => context?.links.get(id)?.local.id ?? id;
}

export function useCloudActions(printer: PrusaPrinter) {
  const context = useContext(ConnectionsHere);
  return {
    onEdit: () => context?.show(printer, "edit"),
    onRemove: () => context?.show(printer, "remove"),
  };
}
