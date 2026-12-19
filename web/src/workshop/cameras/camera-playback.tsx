import type { CameraPlayback } from "../data/camera-fleet";
import type { Printer } from "../data/printers";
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
  printer: Printer;
  playback: StaticPlayback;
  interval: number;
  play: () => void;
}) {
  if (playback === "snapshot") {
    return <CameraSnapshot printerId={printer.id} name={printer.name} interval={interval} />;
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
