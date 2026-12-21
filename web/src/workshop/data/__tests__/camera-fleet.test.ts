import { expect, test } from "bun:test";
import { coreOneModel, printer } from "../../__tests__/fixtures";
import { cameraLayout } from "../camera";
import { cameraPlayback, cameraResults } from "../camera-fleet";
import { defaultCameraPreferences } from "../camera-preferences";
import { fleetResults, initialFleetView } from "../fleet";
import { combineFleet } from "../prusa-links";

const camera = { kind: "mjpeg", shown: "http://example.test/camera" } as const;
const atlas = printer({ name: "Atlas", id: "a", camera, location: "Upstairs" });
const lab = printer({ name: "Lab", id: "b", camera, location: "Downstairs" });
const core = printer({ name: "Core", id: "c", model: coreOneModel, location: "Outside" });

test("a rotation is per printer, keeps the discovered flips and leaves the source report intact", () => {
  const orientation = {
    rotation: 90,
    flip_horizontal: true,
    flip_vertical: false,
    aspect_ratio: "4:3",
    revision: "1",
  } as const;
  const source = { ...camera, orientation };
  const shared = [
    printer({ camera: source, camera_rotation: 0 }),
    printer({ camera: source }),
    printer({ camera, camera_rotation: 270 }),
  ];
  const { fleet } = combineFleet(shared, [], null);
  const layout = fleet.map(({ camera }) => camera && cameraLayout(camera));
  expect(layout[0]).toMatchObject({ "--camera-transform": "rotate(0deg) scale(-1, 1)", "--camera-ratio": "4 / 3" });
  expect(layout[1]).toMatchObject({ "--camera-transform": "rotate(90deg) scale(-1, 1)", "--camera-ratio": "3 / 4" });
  expect(layout[2]).toMatchObject({ "--camera-transform": "rotate(270deg) scale(1, 1)", "--camera-ratio": "9 / 16" });
  expect(source.orientation.rotation).toBe(90);
});

test("limited cameras allocate across groups in visual order and reserve the floating slot", () => {
  const results = fleetResults([atlas, lab, core], { ...initialFleetView, groupBy: "location" });
  const options = {
    results: cameraResults(results, false),
    preferences: { ...defaultCameraPreferences, liveFeeds: "limited" as const, maxLiveFeeds: 1 },
    loading: false,
    isHidden: () => false,
    isPlayed: () => false,
  };
  expect(options.results.groups.map((group) => group.label)).toEqual(["Downstairs", "Upstairs"]);
  expect([...cameraPlayback({ ...options, floating: null })]).toEqual([
    ["b", "live"],
    ["a", "snapshot"],
  ]);
  expect([...cameraPlayback({ ...options, floating: "a" })]).toEqual([
    ["b", "snapshot"],
    ["a", "floating"],
  ]);
});

test("offline or unsupported cameras do not take a live slot, and explicitly hidden cameras are skipped", () => {
  const offline = printer({ name: "A offline", id: "off", camera, status: "unavailable" });
  const unsupported = printer({
    name: "B unsupported",
    id: "unsupported",
    camera: { kind: "unsupported", shown: "http://example.test/feed.m3u8" },
  });
  const results = fleetResults([offline, unsupported, atlas, lab], initialFleetView);
  const playback = cameraPlayback({
    results,
    preferences: { ...defaultCameraPreferences, liveFeeds: "limited", maxLiveFeeds: 1 },
    floating: null,
    loading: false,
    isHidden: (id) => id === "b",
    isPlayed: () => false,
  });
  expect(playback.get("off")).toBe("offline");
  expect(playback.get("unsupported")).toBe("live");
  expect(playback.get("a")).toBe("live");
  expect(playback.has("b")).toBe(false);
});
