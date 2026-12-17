/** URLs shown as external links must be web addresses without embedded credentials. */
export function webUrl(value: string) {
  const url = URL.parse(value);
  if (!url || !["http:", "https:"].includes(url.protocol)) return null;
  return [url.username, url.password].some(Boolean) ? null : url;
}
