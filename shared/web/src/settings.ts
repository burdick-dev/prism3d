import type { Session } from "./runtime/session";

export interface InstalledSettingsOwner {
  readonly id: string;
  /** Published element tags from the installed build's manifest. */
  readonly settingsSections: readonly string[];
}

/** Input for the /settings route. The document owns identity and release membership. */
export interface SettingsContext {
  readonly session: Session | null;
  readonly installed: readonly InstalledSettingsOwner[];
  readonly ingressPath: string;
  readonly standaloneFilament: boolean;
  readonly climate: boolean;
  readonly invoiceAi: boolean;
}

export interface SettingsRoute extends HTMLElement {
  settingsContext: SettingsContext | undefined;
}

export type SignInPolicy = "loading" | "required" | "open" | "unavailable";
export type SettingsSession = Session & { readonly access: Exclude<Session["access"], { readonly role: "guest" }> };

/** Input for installed Settings contributions, assigned before they connect. */
export interface SectionContext extends Omit<SettingsContext, "session"> {
  readonly session: SettingsSession;
  readonly visible: boolean;
  readonly policy: SignInPolicy;
  readonly returnUrl: URL;
  readonly reportAvailable: (available: boolean) => void;
  readonly reportPolicy: (policy: SignInPolicy) => void;
  /** Navigate to a Settings category/bookmark without discarding other editors. */
  readonly navigate: (href: string) => void;
}

export interface SettingsContribution extends HTMLElement {
  settings: SectionContext | undefined;
}

/** A completed Tailscale status read may have moved Spoolman allowlist entries. */
export const tailnetChanged = "prism3d:tailscale";

export function settingsHref(ingressPath: string, href: string) {
  if (!ingressPath || !href.startsWith("/") || href.startsWith("//") || href.startsWith(`${ingressPath}/`)) return href;
  return `${ingressPath}${href}`;
}
