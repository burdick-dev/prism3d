import type { Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { host, printers } from "./view";

export type Camera = {
  kind: "rtsp" | "webrtc" | "mjpeg" | "usb" | "snapshot" | "unsupported";
  shown?: string;
  buddy?: object;
  mjpeg_fallback?: boolean;
  revision?: string;
  orientation?: { rotation: number; flip_horizontal: boolean; flip_vertical: boolean; revision?: string };
};

export type OverlayPrinter = {
  id: string;
  name: string;
  model: { name: string };
  status?: string | null;
  job_state?: string | null;
  job_name?: string | null;
  job_progress?: number | null;
  print_duration?: number | null;
  remaining_seconds?: number | null;
  plate_cleared?: boolean;
  toolheads?: { active: boolean; temperature: number | null }[];
  nozzle_temp?: number | null;
  bed_temp?: number | null;
  chamber_temp?: number | null;
  details?: { preparing?: boolean; layer?: number | null; total_layers?: number | null };
  camera?: Camera | null;
  camera_rotation?: number;
  overlay_revision?: string[];
};

export class OverlayError extends Error {
  constructor(readonly status: number) {
    super(`Overlay request failed (${status})`);
  }
}

async function request(context: RequestContext, path: string, init?: RequestInit) {
  const response = await context.request(path, init);
  if (!response.ok) throw new OverlayError(response.status);
  return response;
}

/** The existing collection path is /api/printers, without a slash. Settings gates it on Printers being installed. */
export const overlayPrinters: Resource<OverlayPrinter[]> = {
  owner: host,
  key: ["printers"],
  staleTime: 0,
  async read(context) {
    const response = await request(context, "printers");
    const list = await response.json();
    if (!Array.isArray(list)) throw new Error("Missing workshop printers");
    return list;
  },
};

type TokenScope = { printer_id: string; label: string; video: boolean; fields: string[] };
export type OverlayToken = TokenScope & { id: string; expires_at: number; revoked: boolean };
export type Lifetime = 1 | 24 | 720 | 8760;
export type LinkRequest = TokenScope & { revision: string[]; lifetime_hours: Lifetime };
const tokenPath = "overlay-tokens";

export const overlayTokens: Resource<OverlayToken[]> = {
  owner: printers,
  key: [tokenPath],
  staleTime: 0,
  async read(context) {
    const response = await request(context, tokenPath);
    const { tokens } = await response.json();
    if (!Array.isArray(tokens)) throw new Error("Missing overlay tokens");
    return tokens;
  },
};

export function createLink(show: (token: string) => void): Mutation<LinkRequest, void> {
  return {
    owner: printers,
    record: () => overlayTokens.key,
    async write(draft, context) {
      const deliver = show;
      show = () => {};
      const response = await request(context, tokenPath, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(draft),
      });
      const result = await response.json().catch(() => null);
      if (response.status !== 201 || typeof result?.token !== "string" || !result.token) {
        throw new Error("Missing overlay link");
      }
      context.signal.throwIfAborted();
      // The write cache must not hold a bearer token. Pass it directly to this issuance.
      deliver(result.token);
    },
    effects: (_, __, cache) => cache.invalidate(overlayTokens.key),
  };
}

export const revokeToken: Mutation<string, void> = {
  owner: printers,
  record: () => overlayTokens.key,
  async write(id, context) {
    const response = await request(context, `${tokenPath}/${encodeURIComponent(id)}`, { method: "DELETE" });
    if (response.status !== 204) throw new Error("Could not confirm revocation");
  },
  effects: (_, __, cache) => cache.invalidate(overlayTokens.key),
};
