import type { Control, Printer } from "./printers";
import { controlOutcome, notices, type Outcome, removedOutcome, savedOutcome, send } from "./requests";

/** Each write to a printer, as the outcome a person sees. A request that never arrived is "lost". */

const lost: Outcome = { ok: false, notice: notices.lost };

export async function addPrinter(body: unknown): Promise<Outcome> {
  const sent = await send("/api/printers", { method: "POST", body });
  return sent ? savedOutcome(sent.status, sent.error) : lost;
}

export async function savePrinter(id: string, body: unknown): Promise<Outcome> {
  const sent = await send(`/api/printers/${id}`, { method: "POST", body });
  return sent ? savedOutcome(sent.status, sent.error) : lost;
}

export async function removePrinter(printer: Printer): Promise<Outcome> {
  const sent = await send(`/api/printers/${printer.id}`, { method: "DELETE" });
  return sent ? removedOutcome(sent.status, sent.error, printer.name) : lost;
}

export async function controlPrinter(printer: Printer, control: Control): Promise<Outcome> {
  const sent = await send(`/api/printers/${printer.id}/controls`, { method: "POST", body: { control } });
  return sent ? controlOutcome(sent.status, sent.error, printer.name) : lost;
}
