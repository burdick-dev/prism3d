import type { CSSProperties } from "react";

type CameraKind = "rtsp" | "mjpeg" | "webrtc";
export type Rotation = 0 | 90 | 180 | 270;

/** Admin-only editing hints. The secondary URL is represented only by its origin. */
export type CameraConfig = {
  custom: boolean;
  kind: "auto" | "mjpeg" | "snapshot";
  usb_id?: string;
  auto_snapshot?: boolean;
  snapshot?: string;
};

/** Media presentation is public to viewers; discovery choices are admin-only. */
export type Camera = {
  kind: CameraKind | "usb" | "snapshot" | "unsupported";
  /** Opaque source identities; a new separate still need not interrupt video. */
  revision?: string;
  still_revision?: string;
  mjpeg_fallback?: boolean | undefined;
  /** A discovered name or the saved address without credentials and query. */
  shown: string;
  buddy?: { printerId: string; cameraId: string };
  orientation?: {
    rotation: Rotation;
    flip_horizontal: boolean;
    flip_vertical: boolean;
    aspect_ratio: string | null;
    revision?: string;
  };
};

export type DetectedCamera = {
  uid: string;
  name: string;
  enabled: boolean;
  service: string;
  kind: CameraKind | null;
  mjpeg_fallback?: boolean;
};

export type CameraChoices = {
  /** The private discovery report changes even while a manual camera is selected. */
  revision?: string;
  source: string;
  automatic: string | null;
  cameras: readonly DetectedCamera[];
};

/** An explicit angle replaces only the camera's angle, not flips or source identity. */
export function rotated(camera: Camera, rotation?: Rotation): Camera {
  if (rotation === undefined) return camera;
  const original = camera.orientation ?? { flip_horizontal: false, flip_vertical: false, aspect_ratio: null };
  return { ...camera, orientation: { ...original, rotation } };
}

/** Transform only the media, never overlays, pan coordinates or controls. */
export function cameraLayout(camera: Pick<Camera, "orientation">): CSSProperties | undefined {
  const orientation = camera.orientation;
  if (!orientation) return;
  const { rotation, flip_horizontal, flip_vertical, aspect_ratio } = orientation;
  const sideways = rotation % 180 !== 0;
  const [w, h] = (aspect_ratio || "16:9").split(":");
  return {
    "--camera-ratio": sideways ? `${h} / ${w}` : `${w} / ${h}`,
    "--camera-transform": `rotate(${rotation}deg) scale(${flip_horizontal ? -1 : 1}, ${flip_vertical ? -1 : 1})`,
    "--media-width": sideways ? "100cqh" : "100%",
    "--media-height": sideways ? "100cqw" : "100%",
  } as CSSProperties;
}
