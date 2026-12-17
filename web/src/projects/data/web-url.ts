/** URLs shown as external links must be web addresses without embedded credentials. */
export function webUrl(value: string) {
  const url = URL.parse(value);
  if (!url || (url.protocol !== "http:" && url.protocol !== "https:")) return null;
  return url.username || url.password ? null : url;
}
