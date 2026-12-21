import { type ReactNode, useRef } from "react";
import { CameraSurface } from "../card/camera";
import type { FeedLight } from "../card/feed-controls";
import { useSnapshotControl } from "../card/prusa-snapshot";
import { cameraLayout } from "../data/camera";
import type { CameraPlayback } from "../data/camera-fleet";
import { type CameraViews, useCameraViewsHere } from "../data/camera-views";
import type { FleetPrinter } from "../data/fleet-printer";
import { bambuControls, type Camera } from "../data/printers";
import { CameraIdentity, CameraPrintOverlay } from "./camera-overlay";
import { CameraPlaybackView } from "./camera-playback";
import { CameraNotice } from "./camera-row";
import { CameraTileAction, CameraTileActions } from "./camera-tile-actions";
import { useCanFloatCamera } from "./camera-viewport";
import { useFullScreen } from "./full-screen";

export type PlaybackProps = {
  printer: FleetPrinter;
  camera: Camera;
  playback: CameraPlayback;
  interval: number;
  play: () => void;
};

export function CameraTile({
  printer,
  camera,
  playback,
  interval,
  play,
  light,
  showCard,
  collapse,
}: PlaybackProps & { light: FeedLight; showCard: () => void; collapse: () => void }) {
  const tile = useRef<HTMLElement>(null);
  // Fullscreen belongs to the tile, not to the media which can become live or fall back to a snapshot.
  const screen = useFullScreen(tile);
  const snapshot = useSnapshotControl(printer);
  const overlay = (media?: ReactNode) => (
    <TileOverlay
      printer={printer}
      screen={screen}
      playback={playback}
      light={light}
      play={play}
      showCard={showCard}
      collapse={collapse}
      media={media}
    />
  );
  return (
    <article className="camera-tile" ref={tile} aria-label={printer.name}>
      {playback === "live" ? (
        <CameraSurface printerId={printer.id} camera={camera} zoomable={false} overlay={() => overlay()} />
      ) : (
        <div
          className={`camera-feed camera-${playback}`}
          style={cameraLayout(camera)}
          data-oriented={!!camera.orientation}
        >
          {overlay(<CameraPlaybackView printer={printer} playback={playback} interval={interval} play={play} />)}
        </div>
      )}
      {!screen.full && snapshot}
    </article>
  );
}

function TileOverlay({
  printer,
  screen,
  playback,
  light,
  play,
  showCard,
  collapse,
  media,
}: {
  printer: FleetPrinter;
  screen: ReturnType<typeof useFullScreen>;
  playback: CameraPlayback;
  light: FeedLight;
  play: () => void;
  showCard: () => void;
  collapse: () => void;
  media?: ReactNode;
}) {
  const { name } = printer;
  return (
    <>
      <CameraIdentity printer={printer}>
        {!("snapshot" in printer) && <CameraNotice printer={printer} open={showCard} />}
      </CameraIdentity>
      <CameraTileActions>
        <TileWindowAction printer={printer} playback={playback} screen={screen} play={play} />
        <CameraTileAction
          icon="card"
          focusTarget="card"
          label={`Show full card${!("snapshot" in printer) && bambuControls(printer) === "monitoring_only" ? " and controls" : ""}, ${name}`}
          onClick={showCard}
        />
        <CameraTileAction
          icon="collapse"
          focusTarget="collapse"
          label={`Collapse camera, ${name}`}
          onClick={collapse}
        />
      </CameraTileActions>
      {media}
      <CameraPrintOverlay printer={printer} light={light} />
    </>
  );
}

type WindowAction = {
  printer: FleetPrinter;
  playback: CameraPlayback;
  screen: ReturnType<typeof useFullScreen>;
  play: () => void;
};

function TileWindowAction({ printer, playback, screen, play }: WindowAction) {
  const views = useCameraViewsHere();
  const canFloat = useCanFloatCamera();
  if (canFloat && views && !screen.full) {
    return <TileFloat printer={printer} playback={playback} play={play} views={views} />;
  }
  return (
    <CameraTileAction
      icon="full"
      label={`${screen.full ? "Exit full screen" : "Full screen"}, ${printer.name}`}
      onClick={screen.toggle}
      pressed={screen.full}
    />
  );
}

const noFloat = new Set<CameraPlayback>(["offline", "loading", "unavailable"]);

function TileFloat({ printer, playback, play, views }: Omit<WindowAction, "screen"> & { views: CameraViews }) {
  const floating = playback === "floating";
  function float() {
    if (playback === "pause") play();
    views.floatFromFleet(printer.id);
  }
  return (
    <CameraTileAction
      icon="float"
      focusTarget="float"
      label={`${floating ? "Return floating camera" : "Float camera"}, ${printer.name}`}
      onClick={floating ? views.dock : float}
      disabled={noFloat.has(playback) || printer.camera?.kind === "unsupported"}
      pressed={floating}
    />
  );
}
