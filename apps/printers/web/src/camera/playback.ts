import type { BrowserRuntime, Resource, Session } from "@prism3d/shared/runtime";
import type { Camera, Printer } from "../fleet-data/printers";
import { startRelay } from "./relay";
import { type SnapshotView, showSnapshots } from "./snapshots";
import { cameraOwner, cameraPath, type FeedState, feedActive } from "./source";

// A runtime resource observes the document's session changes without another HTTP read.
// Browser-owned media won't be canceled by Query Core when the old session is retired.
const sessionResource: Resource<Session> = {
  owner: cameraOwner,
  key: ["camera-session"],
  read: async ({ session }) => session,
};

export function watchCameraSession(runtime: BrowserRuntime, changed: (session: Session | null) => void) {
  let previous = runtime.session;
  const watch = runtime.watch(sessionResource, () => {
    if (previous !== runtime.session) {
      previous = runtime.session;
      changed(previous);
    }
  });
  return watch.unsubscribe;
}

export type MediaInput = {
  readonly id: Printer["id"];
  readonly camera: Camera;
  readonly mode: "live" | "snapshot";
  readonly fps: number;
  readonly interval: number;
};

function revision(camera: Camera, mode: MediaInput["mode"]) {
  const live = camera.revision ?? camera.orientation?.revision ?? camera.shown;
  return mode === "snapshot" ? (camera.still_revision ?? live) : live;
}

export function playbackKey({ id, camera, mode, fps, interval }: MediaInput) {
  return JSON.stringify([
    id,
    mode,
    camera.kind,
    camera.mjpeg_fallback,
    camera.buddy?.printerId,
    camera.buddy?.cameraId,
    revision(camera, mode),
    mode === "live" ? fps : interval,
  ]);
}

export class CameraMedia {
  state: FeedState = "connecting";
  kind: Camera["kind"] | undefined;
  snapshot: SnapshotView = { state: "loading" };

  private playing: { readonly host: HTMLElement; readonly key: string; readonly stop: () => void } | undefined;

  constructor(private readonly update: () => void) {}

  attach(runtime: BrowserRuntime, host: HTMLElement | undefined, input: MediaInput | undefined) {
    if (!host || !input) {
      this.stop();
      return;
    }
    const key = playbackKey(input);
    if (this.playing?.host === host && this.playing.key === key) return;
    this.stop();
    const path = cameraPath(input.id, input.camera.buddy);
    const source = revision(input.camera, input.mode);
    const stop =
      input.mode === "snapshot"
        ? showSnapshots(
            { runtime, path, revision: source, interval: input.interval, personal: Boolean(input.camera.buddy) },
            (snapshot) => {
              this.snapshot = snapshot;
              this.update();
            },
          )
        : this.live(runtime, host, path, source, input);
    this.playing = { host, key, stop };
    this.update();
  }

  retry() {
    this.stop();
    this.update();
  }

  stop() {
    this.playing?.stop();
    this.playing = undefined;
    this.kind = undefined;
    this.state = "connecting";
    this.snapshot = { state: "loading" };
  }

  private live(runtime: BrowserRuntime, host: HTMLElement, path: string, revision: string, input: MediaInput) {
    let attempt = 0;
    let stop = () => {};
    const start = (kind: Camera["kind"]) => {
      const current = ++attempt;
      stop();
      this.kind = kind;
      this.state = kind === "unsupported" ? "unsupported" : "connecting";
      const release = startRelay({ runtime, host, path, revision, kind, fps: input.fps }, (state) => {
        if (attempt !== current) return;
        if (kind === "webrtc" && input.camera.mjpeg_fallback && !feedActive(state)) {
          start("mjpeg");
          return;
        }
        this.state = state;
        this.update();
      });
      // Unavailable MediaSource can switch to MJPEG before startRelay has returned.
      if (attempt === current) stop = release;
      else release();
    };
    start(input.camera.kind);
    return () => {
      attempt++;
      stop();
    };
  }
}
