import { load, refusal, type Screen, signIn, unchanged, unconfirmed } from "../address-list/requests";
import { type Proxies, proxies } from "./proxies";

/**
 * Trusts `tailscale serve` (ADR 0025): both its loopback addresses, or neither. True once they are
 * trusted; otherwise the reason is the screen's notice. A lost answer reloads the list, which shows
 * whether they were added.
 */
export async function trustTailscaleServe(screen: Screen<Proxies>): Promise<boolean> {
  const response = await fetch(`${proxies.path}/tailscale-serve`, {
    method: "POST",
    credentials: "same-origin",
  }).catch(() => null);
  if (!response) {
    screen.setNotice(unconfirmed);
    await load(proxies, screen);
    return false;
  }
  if (response.status === 401) {
    signIn();
    return false;
  }
  if (response.status === 201) {
    await load(proxies, screen);
    return true;
  }
  screen.setNotice(response.status === 409 ? await refusal(response) : unchanged);
  return false;
}
