import { day } from "../people/people";

/** A device on the tailnet, as the allowlist offers it (ADR 0025). */
export type Device = {
  id: string;
  name: string;
  os: string;
  addresses: string[];
  online: boolean;
  last_seen: string | null;
  /** The name its allowlist entries have, when it is listed. */
  listed_as: string | null;
};

export const devicesPath = "/api/filament/tailscale/devices";
export const pickIntro =
  "Choose a device. Its entry follows the device's tailnet addresses, read again every five minutes and whenever Settings opens.";
export const noDevices = "No devices on the tailnet yet, or none with an address.";

/** The tailnet's devices, or null when no Tailscale token is saved or they could not be read. */
export async function readDevices(): Promise<Device[] | null> {
  const response = await fetch(devicesPath, { credentials: "same-origin" }).catch(() => null);
  if (!response?.ok) return null;
  const body = (await response.json().catch(() => null)) as { devices?: Device[] } | null;
  return body?.devices ?? null;
}

/** Tailscale's name for a system, as a word: linux is Linux, macOS stays macOS. */
function system(os: string): string {
  if (!os) return "Unknown system";
  return os === os.toLowerCase() ? os.charAt(0).toUpperCase() + os.slice(1) : os;
}

/** The device's system and whether it is online, or the entry it is listed as. */
export function deviceLine(device: Device): string {
  if (device.listed_as) return `${system(device.os)} · already listed as ${device.listed_as} · tailnet device`;
  if (device.online) return `${system(device.os)} · online now`;
  return device.last_seen ? `${system(device.os)} · last seen ${day(device.last_seen)}` : system(device.os);
}
