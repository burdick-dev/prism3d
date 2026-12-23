import type { Resource } from "@prism3d/shared/runtime";
import type { Camera, Printer } from "../fleet-data/printers";

export type FeedState =
  | "connecting"
  | "live"
  | "waiting"
  | "unreachable"
  | "unsupported"
  | "unplayable"
  | "page"
  | "liveview"
  | "certificate";
export type ReportFeed = (state: FeedState) => void;

export function feedActive(state: FeedState) {
  return state === "connecting" || state === "live" || state === "waiting";
}

const cameraFailures = ["unsupported", "page", "liveview", "certificate"] as const;

export function failedAs(code: unknown): FeedState {
  return cameraFailures.find((failure) => failure === code) ?? "unreachable";
}

function decodeFailure(body: unknown) {
  return typeof body === "object" && body !== null && "error" in body ? failedAs(body.error) : "unreachable";
}

export const cameraCertificateMessage =
  "The camera certificate could not be verified. Check the printer's address and serial in Edit printer.";

export const cameraOwner = { id: "printers" };

export function cameraPath(id: Printer["id"], buddy?: Camera["buddy"]) {
  return buddy
    ? `prusa-connect/${encodeURIComponent(buddy.printerId)}/camera/${encodeURIComponent(buddy.cameraId)}`
    : `${encodeURIComponent(id)}/camera`;
}

export function rateQuery(fps: number) {
  return fps > 0 ? `?fps=${fps}` : "";
}

export function failureResource(path: string, revision: string): Resource<FeedState> {
  return {
    owner: cameraOwner,
    key: ["camera-failure", path, revision],
    staleTime: 0,
    async read({ request }) {
      const response = await request(`${path}/failure`);
      return response.status === 200 ? decodeFailure(await response.json()) : "unreachable";
    },
  };
}

type Snapshot =
  | { readonly state: "picture"; readonly image: Blob; readonly receivedAt: number }
  | { readonly state: "certificate" | "unavailable" };

export function snapshotResource(path: string, revision: string): Resource<Snapshot> {
  return {
    owner: cameraOwner,
    key: ["camera-snapshot", path, revision],
    staleTime: 0,
    async read({ request }) {
      const response = await request(`${path}/snapshot`);
      if (response.ok) return { state: "picture", image: await response.blob(), receivedAt: Date.now() };
      if (response.status === 502 && decodeFailure(await response.json()) === "certificate") {
        return { state: "certificate" };
      }
      return { state: "unavailable" };
    },
  };
}

/** Server display aspect and rotation are separate from the browser's zoom/pan. */
export function cameraLayout(orientation: Camera["orientation"]) {
  if (!orientation) return {};
  const { flip_horizontal, flip_vertical, aspect_ratio } = orientation;
  const rotation = Number(orientation.rotation);
  const sideways = rotation % 180 !== 0;
  const [width, height] = (aspect_ratio ?? "").split(":").map(Number);
  const valid = Number.isFinite(width) && Number.isFinite(height) && (width ?? 0) > 0 && (height ?? 0) > 0;
  const [w, h] = valid ? [width, height] : [16, 9];
  return {
    "--camera-ratio": sideways ? `${h} / ${w}` : `${w} / ${h}`,
    "--camera-transform": `rotate(${rotation}deg) scale(${flip_horizontal ? -1 : 1}, ${flip_vertical ? -1 : 1})`,
    "--media-width": sideways ? "100cqh" : "100%",
    "--media-height": sideways ? "100cqw" : "100%",
  };
}
