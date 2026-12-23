export const privateRequest = { credentials: "same-origin", redirect: "error", cache: "no-store" } as const;

// Match the exact endpoint before URL parsing can normalize credentials, ports or dot segments.
const endpoints = {
  myminifactory: "https://auth.myminifactory.com/web/authorize?",
  prusa: "https://mcp.prusa3d.com/authorize?",
};
const query = /^(?:[a-zA-Z0-9._~!$&'()*+,;=:@/?-]|%[a-fA-F0-9]{2})+$/;

export function authorizationUrl(provider: keyof typeof endpoints, url: unknown): url is string {
  const prefix = endpoints[provider];
  return typeof url === "string" && url.startsWith(prefix) && query.test(url.slice(prefix.length));
}
