import { html } from "lit";
import { banner, speed } from "./controls";
import type { Clip, Seconds } from "./library";
import { videoSource } from "./video-sources";

export interface Trim {
  readonly start: Seconds;
  readonly end: Seconds;
}

function media(event: Event) {
  return event.currentTarget instanceof HTMLVideoElement && event.currentTarget.isConnected
    ? event.currentTarget
    : undefined;
}

export class Player {
  private rate = 1;
  private failed = false;
  duration = 0;

  constructor(
    private readonly redraw: () => void,
    private readonly refresh: () => void,
  ) {}

  private metadata(video: HTMLVideoElement) {
    this.failed = false;
    if (Number.isFinite(video.duration)) this.duration = video.duration;
    this.redraw();
  }

  private syncRate(rate: number) {
    if (this.rate === rate) return;
    this.rate = rate;
    this.redraw();
  }

  render(clip: Clip, url: string, trim?: Trim, controls?: unknown) {
    return html`<div class="printers-timelapses-card printers-timelapses-player">
      <video class="printers-timelapses-video" aria-label=${clip.name} ${videoSource(url)}
        controls .muted=${true} playsinline preload="metadata"
        @loadedmetadata=${(event: Event) => {
          const video = media(event);
          if (video) this.metadata(video);
        }}
        @error=${(event: Event) => {
          if (!media(event)) return;
          this.failed = true;
          this.redraw();
          // Native media errors do not expose the conflict status from an old revision.
          this.refresh();
        }}
        @ratechange=${(event: Event) => {
          const video = media(event);
          if (video) this.syncRate(video.playbackRate);
        }}
        @play=${(event: Event) => {
          const video = media(event);
          if (video && trim && (video.currentTime < trim.start || video.currentTime >= trim.end)) {
            video.currentTime = trim.start;
          }
        }}
        @timeupdate=${(event: Event) => {
          const video = media(event);
          if (video && trim && !video.paused && video.currentTime >= trim.end) video.pause();
        }}></video>
      ${this.failed ? banner("Could not play this video. Try downloading the MP4.", "video_failed") : null}
      ${speed("Playback speed", this.rate, (rate, event) => {
        const video = (event.currentTarget instanceof HTMLElement ? event.currentTarget : undefined)
          ?.closest(".printers-timelapses-player")
          ?.querySelector<HTMLVideoElement>(".printers-timelapses-video");
        if (video) video.playbackRate = rate;
        this.syncRate(rate);
      })}
      ${controls}
    </div>`;
  }
}
