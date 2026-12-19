import { type ReactNode, type RefObject, useRef } from "react";
import { CameraSurface } from "../card/camera";
import type { FeedLight } from "../card/feed-controls";
import type { CameraPlayback } from "../data/camera-fleet";
import { useCameraViewsHere } from "../data/camera-views";
import type { Camera, Printer } from "../data/printers";
import { CameraIdentity, CameraPrintOverlay } from "./camera-overlay";
import { CameraPlaybackView } from "./camera-playback";
import { CameraNotice } from "./camera-row";
import { CameraTileAction, CameraTileActions } from "./camera-tile-actions";
import { useCanFloatCamera } from "./camera-viewport";
import { useFullScreen } from "./full-screen";

export type PlaybackProps = {
  printer: Printer;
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
  const staticFeed = useRef<HTMLDivElement>(null);
  const overlay = (feed: RefObject<HTMLDivElement | null>, media?: ReactNode) => (
    <TileOverlay
      printer={printer}
      feed={feed}
      playback={playback}
      light={light}
      play={play}
      showCard={showCard}
      collapse={collapse}
      media={media}
    />
  );
  return (
    <article className="camera-tile">
      {playback === "live" ? (
        <CameraSurface printerId={printer.id} camera={camera} zoomable={false} overlay={({ feed }) => overlay(feed)} />
      ) : (
        <div ref={staticFeed} className={`camera-feed camera-${playback}`}>
          {overlay(
            staticFeed,
            <CameraPlaybackView printer={printer} playback={playback} interval={interval} play={play} />,
          )}
        </div>
      )}
    </article>
  );
}

function TileOverlay({
  printer,
  feed,
  playback,
  light,
  play,
  showCard,
  collapse,
  media,
}: {
  printer: Printer;
  feed: RefObject<HTMLDivElement | null>;
  playback: CameraPlayback;
  light: FeedLight;
  play: () => void;
  showCard: () => void;
  collapse: () => void;
  media?: ReactNode;
}) {
  const views = useCameraViewsHere();
  const canFloat = useCanFloatCamera();
  const screen = useFullScreen(feed);
  const { id, name } = printer;
  const floating = playback === "floating";
  return (
    <>
      <CameraIdentity printer={printer}>
        <CameraNotice printer={printer} open={showCard} />
      </CameraIdentity>
      <CameraTileActions>
        {canFloat && views ? (
          <CameraTileAction
            icon="float"
            focusTarget="float"
            label={`${floating ? "Return floating camera" : "Float camera"}, ${name}`}
            onClick={() => {
              if (floating) views.dock();
              else {
                if (playback === "pause") play();
                views.floatFromFleet(id);
              }
            }}
            disabled={
              playback === "offline" ||
              playback === "loading" ||
              playback === "unavailable" ||
              printer.camera?.kind === "unsupported"
            }
            pressed={floating}
          />
        ) : (
          <CameraTileAction
            icon="full"
            label={`${screen.full ? "Exit full screen" : "Full screen"}, ${name}`}
            onClick={screen.toggle}
            pressed={screen.full}
          />
        )}
        <CameraTileAction icon="card" focusTarget="card" label={`Show full card, ${name}`} onClick={showCard} />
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
