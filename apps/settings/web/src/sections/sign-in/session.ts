import type { BrowserRuntime, Session } from "@prism3d/shared/runtime";
import { LitElement } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { settingsRuntime } from "../../settings-runtime";

export const host = { id: "host" };

export interface SectionSession {
  readonly runtime: BrowserRuntime;
  readonly session: Session;
}

export abstract class LocalSettingsSection extends LitElement {
  static override properties = { settings: { attribute: false }, runtime: { attribute: false } };
  declare settings: SectionContext | undefined;
  declare runtime: BrowserRuntime | undefined;

  protected override createRenderRoot() {
    return this;
  }

  /** Do not bind a retained Settings pane to a different session than the one that placed it. */
  protected sectionSession(admin = false): SectionSession | undefined {
    const { settings } = this;
    if (!this.isConnected || !settings || settings.ingressPath) return;
    const access = settings.session.access;
    if (admin && access.role !== "admin") return;
    const runtime = this.runtime ?? settingsRuntime(this);
    const session = runtime.session;
    const current = session?.access;
    if (
      session &&
      session.epoch === settings.session.epoch &&
      current &&
      current.role !== "guest" &&
      current.role === access.role &&
      current.profile === access.profile &&
      current.version === access.version
    ) {
      return { runtime, session };
    }
    return undefined;
  }

  protected isCurrent(lease: SectionSession | undefined) {
    return Boolean(this.isConnected && lease && lease.session === this.sectionSession()?.session);
  }
}

export function signIn(document: Document, settings: SectionContext) {
  const { pathname, search, hash } = document.defaultView?.location ?? settings.returnUrl;
  const next = pathname === "/settings" ? pathname + search + hash : "/settings";
  document.defaultView?.location.assign(`/login?next=${encodeURIComponent(next)}`);
}

export function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function listOf<T>(value: unknown, isItem: (item: unknown) => item is T): value is T[] {
  return Array.isArray(value) && value.every(isItem);
}

export const text = (value: unknown): value is string => typeof value === "string";
export const nullableText = (value: unknown): value is string | null => value === null || text(value);

export const json = (response: Response): Promise<unknown> => response.json().catch(() => null);

export async function refusal(response: Response, fallback: string): Promise<string> {
  const body = await json(response);
  return record(body) && text(body["error"]) ? body["error"] : fallback;
}

export class SettingsReadError extends Error {
  constructor(readonly status: number) {
    super(`Settings read returned ${status}`);
  }
}
