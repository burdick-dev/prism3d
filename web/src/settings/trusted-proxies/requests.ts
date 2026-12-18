import { type Screen, send } from "../address-list/requests";
import { type Proxies, proxies } from "./proxies";

/**
 * Trusts `tailscale serve` (ADR 0025): both its loopback addresses, or neither. True once they are
 * trusted; otherwise the screen's notice says why, or that the answer was lost and the list reread.
 */
export async function trustTailscaleServe(screen: Screen<Proxies>): Promise<boolean> {
  const sent = await send(proxies, `${proxies.path}/tailscale-serve`, {}, screen);
  if (sent === "done") return true;
  if (sent !== "lost") screen.setNotice(sent);
  return false;
}
