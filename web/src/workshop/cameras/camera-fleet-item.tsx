import "./camera-fleet.css";
import { useLayoutEffect, useRef } from "react";
import { CameraView } from "../card/camera";
import { feedLight } from "../card/feed-controls";
import { FleetCard, type FleetCardData } from "../card/fleet-card";
import { PlaceMessage } from "../card/place-message";
import { cameraLayout } from "../data/camera";
import type { CameraCardMode, CameraPlayback } from "../data/camera-fleet";
import { useCameraViewsHere } from "../data/camera-views";
import { aboutCamera } from "../data/errors";
import type { FleetPrinter } from "../data/fleet-printer";
import type { Camera } from "../data/printers";
import type { FleetDisplay } from "../data/use-fleet-display";
import { CameraPlaybackView } from "./camera-playback";
import { CameraRow } from "./camera-row";
import { CameraTile } from "./camera-tile";
import { CameraTileAction } from "./camera-tile-actions";

type Display = Pick<FleetDisplay, "cameraCard" | "showCameraCard" | "playCamera" | "toggleCameraMedia" | "cameraMuted">;
type CameraItem = {
  card: FleetCardData;
  display: Display;
  playback: CameraPlayback;
  interval: number;
};

function cameraLight(card: FleetCardData) {
  return "personal" in card ? null : feedLight(card.printer, card.actions?.onControl);
}

export function CameraFleetItem({ card, display, playback, interval }: CameraItem) {
  const { printer } = card;
  const { id, camera } = printer;
  const mode = display.cameraCard(id);
  const views = useCameraViewsHere();
  const slot = useRef<HTMLDivElement>(null);
  const focus = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (!focus.current) return;
    slot.current?.querySelector<HTMLElement>(`[data-camera-focus="${focus.current}"]`)?.focus({ preventScroll: true });
    focus.current = null;
  }, [mode, playback]);

  function change(next: CameraCardMode, to: string) {
    focus.current = to;
    if (next === "row" && views?.floating === id) views.dock();
    display.showCameraCard(id, next);
  }

  function play() {
    focus.current = mode === "card" ? "return" : "card";
    display.playCamera(id);
  }

  const showCard = () => change("card", "return");
  const returnButton = (
    <CameraTileAction
      focusTarget="return"
      icon="collapse"
      label={`Return to camera, ${card.printer.name}`}
      onClick={() => change("tile", "card")}
    />
  );
  return (
    <div className="camera-fleet-item" data-camera-printer={id} ref={slot}>
      {mode === "card" ? (
        <FleetPrinterCard
          card={card}
          playback={playback}
          interval={interval}
          play={play}
          display={display}
          headerAction={returnButton}
        />
      ) : mode === "row" || !camera ? (
        <CameraRow printer={printer} open={() => change("tile", "collapse")} showCard={showCard} />
      ) : (
        <CameraTile
          printer={printer}
          camera={camera}
          playback={playback}
          interval={interval}
          play={play}
          light={cameraLight(card)}
          showCard={showCard}
          collapse={() => change("row", "reopen")}
        />
      )}
    </div>
  );
}

function FleetPrinterCard({
  display,
  playback,
  interval,
  play,
  headerAction,
  card,
}: CameraItem & {
  play: () => void;
  headerAction: React.ReactNode;
}) {
  const { printer } = card;
  const { id, camera } = printer;
  const views = useCameraViewsHere();
  const muted = display.cameraMuted(id);
  const waiting = playback === "pause" && !muted;
  function toggle() {
    if (waiting) return display.playCamera(id);
    if (views?.floating === id) views.dock();
    display.toggleCameraMedia(id);
  }
  return (
    <FleetCard
      card={card}
      cameraSlot={{
        feed:
          camera && !muted ? (
            <FullCardFeed
              printer={printer}
              camera={camera}
              playback={playback}
              interval={interval}
              play={play}
              light={cameraLight(card)}
            />
          ) : null,
        open: !muted && !waiting && playback !== "offline",
        onToggle: toggle,
      }}
      headerAction={headerAction}
    />
  );
}

function FullCardFeed({
  printer,
  camera,
  playback,
  interval,
  play,
  light,
}: {
  printer: FleetPrinter;
  camera: Camera;
  playback: CameraPlayback;
  interval: number;
  play: () => void;
  light: ReturnType<typeof feedLight>;
}) {
  const views = useCameraViewsHere();
  const warning = "snapshot" in printer ? undefined : printer.errors?.find(aboutCamera);
  return (
    <section className="card-camera" aria-label={`${printer.name} card camera`}>
      <h3>Camera</h3>
      {playback === "live" ? (
        <CameraView
          printerId={printer.id}
          camera={camera}
          light={light}
          onFloat={() => views?.floatFromFleet(printer.id)}
        />
      ) : (
        <div
          className={`camera-feed camera-${playback}`}
          style={cameraLayout(camera)}
          data-oriented={!!camera.orientation}
        >
          <CameraPlaybackView printer={printer} playback={playback} interval={interval} play={play} />
        </div>
      )}
      {warning ? <PlaceMessage error={warning} /> : null}
    </section>
  );
}
