import { useQuery } from "@tanstack/react-query";
import { useEffect } from "react";
import { refresh, workshopClient } from "./query";

export type CameraPreferences = {
  liveFeeds: "all" | "limited" | "paused";
  maxFps: number;
  maxLiveFeeds: number;
  snapshotIntervalSeconds: number;
  showWithoutCamera: boolean;
};

export type ProfileCameraPreferences = CameraPreferences & { profileScope: string };

export const defaultCameraPreferences: CameraPreferences = {
  liveFeeds: "all",
  maxFps: 0,
  maxLiveFeeds: 2,
  snapshotIntervalSeconds: 10,
  showWithoutCamera: true,
};

export const cameraFeedLimits = Array.from({ length: 16 }, (_, index) => index + 1);
export const cameraFrameRates = [0, 1, 2, 5, 10, 15];
export const cameraSnapshotIntervals = [5, 10, 15, 30, 60, 120];

const path = "/api/printers/camera-preferences";
const key = ["camera-preferences"] as const;

async function read(signal: AbortSignal): Promise<ProfileCameraPreferences | null> {
  const response = await fetch(path, { credentials: "same-origin", signal });
  if (response.status === 401 || response.status === 404) return null;
  if (!response.ok) throw new Error("Could not read the camera preferences");
  return decode(await response.json());
}

function decode(body: Record<string, unknown>): ProfileCameraPreferences {
  const {
    live_feeds: liveFeeds,
    max_fps: maxFps = defaultCameraPreferences.maxFps,
    max_live_feeds: maxLiveFeeds,
    snapshot_interval_seconds: snapshotIntervalSeconds,
    show_without_camera: showWithoutCamera,
    profile_scope: profileScope,
  } = body;
  if (typeof showWithoutCamera !== "boolean") throw new Error("Invalid camera row visibility");
  if (typeof profileScope !== "string" || !profileScope) throw new Error("Missing camera preference scope");
  return {
    liveFeeds: liveMode(liveFeeds),
    maxFps: chooseNumber(maxFps, cameraFrameRates),
    maxLiveFeeds: chooseNumber(maxLiveFeeds, cameraFeedLimits),
    snapshotIntervalSeconds: chooseNumber(snapshotIntervalSeconds, cameraSnapshotIntervals),
    showWithoutCamera,
    profileScope,
  };
}

function liveMode(value: unknown): CameraPreferences["liveFeeds"] {
  if (value === "all" || value === "limited" || value === "paused") return value;
  throw new Error("Unknown camera playback mode");
}

function chooseNumber(value: unknown, allowed: readonly number[]) {
  if (typeof value === "number" && allowed.includes(value)) return value;
  throw new Error("Invalid numeric camera preference");
}

export function useCameraPreferences(enabled = true) {
  const query = useQuery(
    { queryKey: key, queryFn: ({ signal }) => read(signal), enabled, staleTime: 0, gcTime: 0 },
    workshopClient,
  );
  const { refetch } = query;
  useEffect(() => {
    if (!enabled) return;
    function onFocus() {
      // Another tab may have changed the workshop session.
      void refetch({ cancelRefetch: false });
    }
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [enabled, refetch]);
  return query;
}

/** Only Settings writes; the scope guards against edits after the signed-in profile changes. */
export async function saveCameraPreferences({
  current,
  patch,
}: {
  current: ProfileCameraPreferences;
  patch: Partial<CameraPreferences>;
}): Promise<"saved" | "profile-changed"> {
  const preferences = { ...current, ...patch };
  const response = await fetch(path, {
    method: "PUT",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      live_feeds: preferences.liveFeeds,
      // Omission preserves a newer limit from another tab; zero explicitly restores Original.
      max_fps: patch.maxFps,
      max_live_feeds: preferences.maxLiveFeeds,
      snapshot_interval_seconds: preferences.snapshotIntervalSeconds,
      show_without_camera: preferences.showWithoutCamera,
      profile_scope: current.profileScope,
    }),
  });
  const profileChanged = response.status === 412 || response.status === 401;
  if (!profileChanged && !response.ok) throw new Error("Could not save the camera preferences");
  // A PUT has no body. Re-read the active session instead of putting the submitted profile into the cache.
  await refresh(key);
  return profileChanged ? "profile-changed" : "saved";
}
