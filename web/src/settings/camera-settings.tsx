import { useMutation } from "@tanstack/react-query";
import { useId } from "react";
import { Banner, Button, Select } from "../ui";
import {
  type CameraPreferences,
  cameraFeedLimits,
  cameraFrameRates,
  cameraSnapshotIntervals,
  saveCameraPreferences,
  useCameraPreferences,
} from "./legacy-printers/camera-preferences";
import { workshopClient } from "./legacy-printers/query";
import { useSectionAvailability } from "./availability";
import { SettingsHeading } from "./heading";
import "./printer-settings.css";

const modes = {
  all: "All open tiles",
  limited: "A set number",
  paused: "Paused until played",
} satisfies Record<CameraPreferences["liveFeeds"], string>;

export function CameraSettings() {
  const preference = useCameraPreferences();
  const save = useMutation({ mutationFn: saveCameraPreferences }, workshopClient);
  const heading = useId();
  const current = preference.data;
  useSectionAvailability("camerasView", current === null);
  if (current === null) return null;

  function change(patch: Partial<CameraPreferences>) {
    if (!current || preference.isFetching || save.isPending) return;
    save.mutate({ current, patch });
  }

  return (
    <section className="settings-card printer-settings" aria-labelledby={heading}>
      <SettingsHeading title="Cameras view" scope="Your profile" id={heading} />
      {preference.isError ? (
        <>
          <Banner code="read_failed">Could not read the Cameras view settings.</Banner>
          <Button
            type="button"
            variant="secondary"
            disabled={preference.isFetching}
            onClick={() => void preference.refetch()}
          >
            Try again
          </Button>
        </>
      ) : current ? (
        <>
          {save.data === "profile-changed" ? (
            <Banner code="profile_changed">
              Your signed-in profile changed. Review the Cameras view settings and try again.
            </Banner>
          ) : null}
          {save.isError && save.variables?.current.profileScope === current.profileScope ? (
            <Banner code="save_failed">Could not save the Cameras view settings. Try again.</Banner>
          ) : null}
          <CameraControls current={current} busy={preference.isFetching || save.isPending} change={change} />
        </>
      ) : (
        <p role="status">Loading the Cameras view settings…</p>
      )}
    </section>
  );
}

type CameraControlProps = {
  current: CameraPreferences;
  busy: boolean;
  change: (patch: Partial<CameraPreferences>) => void;
};

function CameraControls(props: CameraControlProps) {
  const { current, busy, change } = props;
  const hint = useId();
  const showWithoutCameraLabel = useId();
  return (
    <>
      <div className="printer-settings-controls">
        <Select
          label="Live feeds"
          aria-describedby={hint}
          value={current.liveFeeds}
          disabled={busy}
          onChange={(event) => change({ liveFeeds: event.target.value as CameraPreferences["liveFeeds"] })}
        >
          {Object.entries(modes).map(([mode, label]) => (
            <option key={mode} value={mode}>
              {label}
            </option>
          ))}
        </Select>
        <MaximumFrameRate {...props} />
        {current.liveFeeds === "limited" ? (
          <>
            <Select
              label="Maximum live feeds"
              value={current.maxLiveFeeds}
              disabled={busy}
              onChange={(event) => change({ maxLiveFeeds: Number(event.target.value) })}
            >
              {cameraFeedLimits.map((limit) => (
                <option key={limit}>{limit}</option>
              ))}
            </Select>
            <Select
              label="Refresh other tiles every"
              value={current.snapshotIntervalSeconds}
              disabled={busy}
              onChange={(event) => change({ snapshotIntervalSeconds: Number(event.target.value) })}
            >
              {cameraSnapshotIntervals.map((seconds) => (
                <option key={seconds} value={seconds}>
                  {seconds} seconds
                </option>
              ))}
            </Select>
          </>
        ) : null}
        <div className="camera-view-toggle">
          <span id={showWithoutCameraLabel}>Show printers without a camera</span>
          <button
            type="button"
            className="switch"
            role="switch"
            aria-checked={current.showWithoutCamera}
            aria-labelledby={showWithoutCameraLabel}
            disabled={busy}
            onClick={() => change({ showWithoutCamera: !current.showWithoutCamera })}
          />
        </div>
      </div>
      <p className="hint printer-settings-help" id={hint}>
        Live feeds: All open tiles, A set number, or Paused until played. With a set number, tiles over the limit show a
        snapshot. Collapsing a tile always stops its feed.
      </p>
    </>
  );
}

function MaximumFrameRate({ current, busy, change }: CameraControlProps) {
  const hint = useId();
  return (
    <>
      <Select
        label="Maximum frame rate"
        aria-describedby={hint}
        value={current.maxFps}
        disabled={busy}
        onChange={(event) => change({ maxFps: Number(event.target.value) })}
      >
        {cameraFrameRates.map((fps) => (
          <option key={fps} value={fps}>
            {fps === 0 ? "Original" : `${fps} fps`}
          </option>
        ))}
      </Select>
      <p className="hint" id={hint}>
        Limits each live feed across all printer views without affecting snapshot refresh or other viewers. With a
        limit, RTSP and WebRTC feeds show only key frames, so the actual frame rate may be lower.
      </p>
    </>
  );
}
