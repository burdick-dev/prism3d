import type { Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { printers } from "./view";

export const fleetLayouts = { cards: "Cards", compact: "Compact", cameras: "Cameras" };
export type FleetLayout = keyof typeof fleetLayouts;
export type FleetPreference = { layout: FleetLayout; profileScope: string };

export const cameraModes = { all: "All open tiles", limited: "A set number", paused: "Paused until played" };
export const cameraFeedLimits = Array.from({ length: 16 }, (_, index) => index + 1);
export const cameraFrameRates = [0, 1, 2, 5, 10, 15];
export const cameraSnapshotIntervals = [5, 10, 15, 30, 60, 120];
export type CameraPreferences = {
  liveFeeds: keyof typeof cameraModes;
  maxFps: number;
  maxLiveFeeds: number;
  snapshotIntervalSeconds: number;
  showWithoutCamera: boolean;
  profileScope: string;
};

export const thresholds = {
  acceptance: "Printer acceptance",
  first_flow: "First filament flow (default)",
  completion: "Successful completion",
};
export type Policy = { threshold: keyof typeof thresholds; revision: string };

const fleetPath = "display-preference";
const cameraPath = "camera-preferences";
const policyPath = "recording-policy";

export class SettingUnavailable extends Error {
  constructor(readonly status: number) {
    super(`Setting unavailable (${status})`);
  }
}

export class ReadbackFailed extends Error {
  constructor(cause: unknown) {
    super("Could not confirm saved settings", { cause });
  }
}

async function confirm<T>(resource: Resource<T>, context: RequestContext) {
  try {
    return await resource.read(context);
  } catch (error) {
    if (error instanceof SettingUnavailable) throw error;
    throw new ReadbackFailed(error);
  }
}

function put(context: RequestContext, path: string, body: object) {
  return context.request(path, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}

async function read<T>(request: RequestContext["request"], path: string, decode: (response: Response) => Promise<T>) {
  const response = await request(path);
  if (response.status === 404) return null;
  if (response.status === 401 || response.status === 403) throw new SettingUnavailable(response.status);
  if (!response.ok) throw new Error("Settings read failed");
  return decode(response);
}

function named<T extends string>(choices: Record<T, string>, value: unknown): T {
  if (typeof value === "string" && Object.hasOwn(choices, value)) return value as T;
  throw new Error("Unknown preference");
}

function scope(value: unknown) {
  if (typeof value === "string" && value) return value;
  throw new Error("Missing profile scope");
}

export const fleetPreference: Resource<FleetPreference | null> = {
  owner: printers,
  key: [fleetPath],
  staleTime: 0,
  read: ({ request }) =>
    read(request, fleetPath, async (response) => {
      const { default_view, profile_scope } = await response.json();
      return { layout: named(fleetLayouts, default_view), profileScope: scope(profile_scope) };
    }),
};

export type ProfileSave<T> = { outcome: "saved" | "profile-changed" | "unchanged"; data: T | null };
type FleetChange = { current: FleetPreference; layout: FleetLayout };

export const saveFleet: Mutation<FleetChange, ProfileSave<FleetPreference>> = {
  owner: printers,
  record: () => fleetPreference.key,
  async write({ current, layout }, context) {
    let saved = false;
    if (current.layout !== layout) {
      const response = await put(context, fleetPath, { default_view: layout, profile_scope: current.profileScope });
      saved = response.ok;
      if (!saved && response.status !== 412 && response.status !== 401)
        throw new Error("Could not save the default view");
    }
    const data = await confirm(fleetPreference, context);
    if (data?.profileScope !== current.profileScope) return { outcome: "profile-changed", data };
    return { outcome: saved ? "saved" : "unchanged", data };
  },
  effects(result, _, cache) {
    cache.replace(fleetPreference, result.data);
  },
};

function numberChoice(value: unknown, choices: readonly number[]) {
  if (typeof value === "number" && choices.includes(value)) return value;
  throw new Error("Unknown numeric preference");
}

export const cameraPreferences: Resource<CameraPreferences | null> = {
  owner: printers,
  key: [cameraPath],
  staleTime: 0,
  read: ({ request }) =>
    read(request, cameraPath, async (response) => {
      const {
        live_feeds,
        max_fps = 0,
        max_live_feeds,
        snapshot_interval_seconds,
        show_without_camera,
        profile_scope,
      } = await response.json();
      if (typeof show_without_camera !== "boolean") throw new Error("Invalid camera row visibility");
      return {
        liveFeeds: named(cameraModes, live_feeds),
        maxFps: numberChoice(max_fps, cameraFrameRates),
        maxLiveFeeds: numberChoice(max_live_feeds, cameraFeedLimits),
        snapshotIntervalSeconds: numberChoice(snapshot_interval_seconds, cameraSnapshotIntervals),
        showWithoutCamera: show_without_camera,
        profileScope: scope(profile_scope),
      };
    }),
};

type CameraChange = { current: CameraPreferences; patch: Partial<Omit<CameraPreferences, "profileScope">> };

export const saveCamera: Mutation<CameraChange, ProfileSave<CameraPreferences>> = {
  owner: printers,
  record: () => cameraPreferences.key,
  async write({ current, patch }, context) {
    const next = { ...current, ...patch };
    const response = await put(context, cameraPath, {
      live_feeds: next.liveFeeds,
      // Omission preserves a newer frame rate from another tab. Zero explicitly restores Original.
      max_fps: patch.maxFps,
      max_live_feeds: next.maxLiveFeeds,
      snapshot_interval_seconds: next.snapshotIntervalSeconds,
      show_without_camera: next.showWithoutCamera,
      profile_scope: current.profileScope,
    });
    const changed = response.status === 412 || response.status === 401;
    if (!changed && !response.ok) throw new Error("Could not save the Cameras view settings");
    // The PUT has no complete answer. Keep the edit blocked until the server supplies the active preferences.
    const data = await confirm(cameraPreferences, context);
    return { outcome: changed || data?.profileScope !== current.profileScope ? "profile-changed" : "saved", data };
  },
  effects(result, _, cache) {
    cache.replace(cameraPreferences, result.data);
  },
};

async function decodePolicy(response: Response): Promise<Policy> {
  const { threshold, revision } = await response.json();
  if (typeof revision !== "string" || !/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(revision)) {
    throw new Error("Invalid recording policy revision");
  }
  return { threshold: named(thresholds, threshold), revision };
}

export const recordingPolicy: Resource<Policy | null> = {
  owner: printers,
  key: [policyPath],
  staleTime: 0,
  read: async ({ request }) => {
    try {
      return await read(request, policyPath, decodePolicy);
    } catch (error) {
      if (error instanceof SettingUnavailable && error.status === 403) return null;
      throw error;
    }
  },
};

export const savePolicy: Mutation<Policy, { changed: boolean; data: Policy | null }> = {
  owner: printers,
  record: () => recordingPolicy.key,
  async write(policy, context) {
    const response = await put(context, policyPath, policy);
    if (response.status === 409) return { changed: true, data: await confirm(recordingPolicy, context) };
    if (response.status === 403 || response.status === 404) return { changed: false, data: null };
    if (response.status === 401) throw new SettingUnavailable(401);
    if (!response.ok) throw new Error("Could not save the recording threshold");
    return { changed: false, data: await decodePolicy(response) };
  },
  effects(result, _, cache) {
    cache.replace(recordingPolicy, result.data);
  },
};
