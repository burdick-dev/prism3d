import "./camera-fleet.css";
import { useLayoutEffect, useRef } from "react";
import { CameraView } from "../card/camera";
import { feedLight } from "../card/feed-controls";
import { PlaceMessage } from "../card/place-message";
import { type CardActions, PrinterCard } from "../card/printer-card";
import type { CameraCardMode, CameraPlayback } from "../data/camera-fleet";
import { useCameraViewsHere } from "../data/camera-views";
import { aboutCamera } from "../data/errors";
import type { Camera, Printer } from "../data/printers";
import type { FleetDisplay } from "../data/use-fleet-display";
import type { PrinterPowerReading } from "../data/use-power-readings";
import { CameraPlaybackView } from "./camera-playback";
import { CameraRow } from "./camera-row";
import { CameraTile } from "./camera-tile";
import { CameraTileAction } from "./camera-tile-actions";

type Display = Pick<FleetDisplay, "cameraCard" | "showCameraCard" | "playCamera" | "toggleCameraMedia" | "cameraMuted">;
type CardData = {
  printer: Printer;
  actions?: CardActions;
  printTotal?: string;
  powerReading?: PrinterPowerReading;
  refreshPower: () => void;
};

export function CameraFleetItem({
  display,
  playback,
  interval,
  ...card
}: CardData & {
  display: Display;
  playback: CameraPlayback;
  interval: number;
}) {
  const { printer, actions } = card;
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
  const media = { printer, playback, interval, play };
  const light = feedLight(printer, actions?.onControl);
  return (
    <div className="camera-fleet-item" data-camera-printer={id} ref={slot}>
      {mode === "card" ? (
        <FleetPrinterCard
          {...card}
          playback={playback}
          interval={interval}
          play={play}
          display={display}
          returnToTile={() => change("tile", "card")}
        />
      ) : mode === "row" || !camera ? (
        <CameraRow printer={printer} open={() => change("tile", "collapse")} showCard={showCard} />
      ) : (
        <CameraTile
          {...media}
          camera={camera}
          light={light}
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
  returnToTile,
  ...card
}: CardData & {
  display: Display;
  playback: CameraPlayback;
  interval: number;
  play: () => void;
  returnToTile: () => void;
}) {
  const { printer, actions } = card;
  const { id, name, camera } = printer;
  const views = useCameraViewsHere();
  const muted = display.cameraMuted(id);
  const waiting = playback === "pause" && !muted;
  function toggle() {
    if (waiting) return display.playCamera(id);
    if (views?.floating === id) views.dock();
    display.toggleCameraMedia(id);
  }
  return (
    <PrinterCard
      {...card}
      cameraSlot={{
        feed:
          camera && !muted ? (
            <FullCardFeed
              printer={printer}
              camera={camera}
              playback={playback}
              interval={interval}
              play={play}
              light={feedLight(printer, actions?.onControl)}
            />
          ) : null,
        open: !muted && !waiting && playback !== "offline",
        onToggle: toggle,
      }}
      headerAction={
        <CameraTileAction
          focusTarget="return"
          icon="collapse"
          label={`Return to camera, ${name}`}
          onClick={returnToTile}
        />
      }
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
  printer: Printer;
  camera: Camera;
  playback: CameraPlayback;
  interval: number;
  play: () => void;
  light: ReturnType<typeof feedLight>;
}) {
  const views = useCameraViewsHere();
  const warning = printer.errors?.find(aboutCamera);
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
        <div className={`camera-feed camera-${playback}`}>
          <CameraPlaybackView printer={printer} playback={playback} interval={interval} play={play} />
        </div>
      )}
      {warning ? <PlaceMessage error={warning} /> : null}
    </section>
  );
}
