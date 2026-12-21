import type { CameraPlayback } from "../data/camera-fleet";
import type { FleetPrinter } from "../data/fleet-printer";
import { CameraSnapshot } from "./camera-snapshot";

type StaticPlayback = Exclude<CameraPlayback, "live">;
const placeholders = {
  floating: "Playing in floating view",
  offline: "Printer offline",
  loading: "Loading camera preferences…",
  unavailable: "Camera preferences unavailable",
};

export function CameraPlaybackView({
  printer,
  playback,
  interval,
  play,
}: {
  printer: FleetPrinter;
  playback: StaticPlayback;
  interval: number;
  play: () => void;
}) {
  if (playback === "snapshot") {
    return (
      <CameraSnapshot
        key={printer.camera?.still_revision ?? printer.camera?.revision ?? printer.camera?.orientation?.revision}
        printerId={printer.id}
        name={printer.name}
        interval={interval}
        buddy={printer.camera?.buddy}
      />
    );
  }
  if (playback === "pause") {
    return (
      <div className="camera-placeholder camera-play">
        <button type="button" aria-label={`Play camera, ${printer.name}`} onClick={play}>
          <span aria-hidden="true">▶</span>
          Feed paused · Play
        </button>
      </div>
    );
  }
  return <p className="camera-placeholder">{placeholders[playback]}</p>;
}
