import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { snapshotResource } from "./source";

export type SnapshotView =
  | { readonly state: "loading" | "unavailable" | "certificate" }
  | { readonly state: "picture"; readonly url: string; readonly age: number };

interface SnapshotRequest {
  readonly runtime: BrowserRuntime;
  readonly path: string;
  readonly revision: string;
  readonly interval: number;
  readonly personal: boolean;
}

type Schedule = (task: () => void, milliseconds: number) => () => void;

const repeating: Schedule = (task, milliseconds) => {
  const interval = setInterval(task, milliseconds);
  return () => clearInterval(interval);
};

export function showSnapshots(
  { runtime, path, revision, interval, personal }: SnapshotRequest,
  show: (view: SnapshotView) => void,
  schedule = repeating,
) {
  let picture: { url: string; receivedAt: number } | undefined;
  function discard() {
    if (picture) URL.revokeObjectURL(picture.url);
    picture = undefined;
  }
  function agePicture() {
    if (!picture) return;
    const age = Math.max(0, Math.floor((Date.now() - picture.receivedAt) / 1000));
    show({ state: "picture", url: picture.url, age });
  }
  function unavailable() {
    if (personal) discard();
    if (!picture) show({ state: "unavailable" });
  }
  const seen = runtime.watch(snapshotResource(path, revision), (value) => {
    if (value.status === "failed") return unavailable();
    if (value.status !== "ready") {
      discard();
      show({ state: "loading" });
      return;
    }
    switch (value.data.state) {
      case "picture":
        discard();
        picture = { url: URL.createObjectURL(value.data.image), receivedAt: value.data.receivedAt };
        agePicture();
        return;
      case "certificate":
        discard();
        show({ state: "certificate" });
        return;
      case "unavailable":
        unavailable();
        return;
      default: {
        const unexpected: never = value.data;
        return unexpected;
      }
    }
  });
  const stopRefresh = schedule(seen.retry, Math.max(1, interval) * 1000);
  const stopClock = schedule(agePicture, 1000);
  return () => {
    seen.unsubscribe();
    stopRefresh();
    stopClock();
    discard();
  };
}
