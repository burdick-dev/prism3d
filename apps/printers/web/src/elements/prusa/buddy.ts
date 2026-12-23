/** Only the documented stream URL or a private IPv4 address; never a credential-bearing URL. */
export function buddyIp(address: string): string | null {
  const ip = address.trim().replace(/^rtsp:\/\/([\d.]+)(?::554)?\/live$/i, "$1");
  const parts = ip.split(".");
  if (parts.length !== 4 || !parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)) {
    return null;
  }
  const [first = 0, second = 0] = parts.map(Number);
  const privateNetwork =
    first === 10 || (first === 172 && second >= 16 && second <= 31) || (first === 192 && second === 168);
  return privateNetwork ? ip : null;
}
