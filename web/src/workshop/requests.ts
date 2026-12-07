/** What a refused add, edit, or remove means to a person. Pure, so it is tested without a browser. */

export const notices = {
  unreachable: "The printer could not be reached. Nothing was saved.",
  needsKey: "Moonraker authorization is on. Enter the API key.",
  invalid: "Check the name, model, and address. Nothing was saved.",
  lost: "The connection was lost. Check the printer list before trying again.",
  unread: "The printer list could not be read.",
  failed: "Prism3D could not save that. Try again.",
  history: (name: string) => `${name} has job history, so it was kept. Nothing was removed.`,
};

export type Outcome = { ok: true } | { ok: false; notice: string; gone?: boolean };

export function formBody(form: HTMLFormElement) {
  const body = new URLSearchParams();
  for (const [key, value] of new FormData(form)) body.set(key, String(value));
  return body;
}

export function savedOutcome(status: number, error: string | undefined): Outcome {
  if (status >= 200 && status < 300) return { ok: true };
  if (status === 404) return { ok: false, notice: "That printer was already removed.", gone: true };
  if (status === 422) {
    if (error === "token") return { ok: false, notice: notices.needsKey };
    if (error === "unreachable" || error === undefined) return { ok: false, notice: notices.unreachable };
    return { ok: false, notice: notices.invalid };
  }
  return { ok: false, notice: notices.failed };
}

export function removedOutcome(status: number, error: string | undefined, name: string): Outcome {
  if ((status >= 200 && status < 300) || status === 404) return { ok: true };
  if (status === 409 && error === "history") return { ok: false, notice: notices.history(name) };
  return { ok: false, notice: notices.failed };
}

export async function send(url: string, init: RequestInit): Promise<{ status: number; error?: string } | null> {
  try {
    const response = await fetch(url, {
      ...init,
      credentials: "same-origin",
      headers: { Accept: "application/json", ...(init.headers ?? {}) },
    });
    const body = response.ok ? null : ((await response.json().catch(() => null)) as { error?: string } | null);
    return { status: response.status, error: body?.error };
  } catch {
    return null;
  }
}
