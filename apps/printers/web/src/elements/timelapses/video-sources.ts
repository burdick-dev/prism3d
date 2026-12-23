import { noChange, type ReactiveController, type ReactiveControllerHost } from "lit";
import { AsyncDirective, directive, type ElementPart } from "lit/async-directive.js";

/** The URL each rendered video should play. Kept out of the DOM so page markup cannot choose it. */
const rendered = new WeakMap<Element, string>();

class VideoSource extends AsyncDirective {
  render(_url: string) {
    return noChange;
  }

  override update({ element }: ElementPart, [url]: [string]) {
    rendered.set(element, url);
    return this.render(url);
  }
}

/** Names the URL that `VideoSources` loads into this `<video>`. */
export const videoSource = directive(VideoSource);

function stop(video: HTMLVideoElement) {
  if (!video.hasAttribute("src")) return;
  // A detached video can keep requesting chunks until its source is explicitly released.
  video.removeAttribute("src");
  video.load();
}

/** Native video uses the runtime's same-origin URL directly so playback can stream byte ranges. */
export class VideoSources implements ReactiveController {
  private readonly sources = new Map<HTMLVideoElement, string>();
  private observer: IntersectionObserver | undefined;

  constructor(private readonly host: ReactiveControllerHost & HTMLElement) {
    host.addController(this);
  }

  private add(video: HTMLVideoElement, url: string) {
    this.sources.set(video, url);
    if (video.hasAttribute("data-tl-thumbnail")) this.observe(video);
    else video.src = url;
  }

  private observe(video: HTMLVideoElement) {
    const Observer = video.ownerDocument.defaultView?.IntersectionObserver;
    if (!Observer) return;
    this.observer ??= new Observer((entries, observer) => {
      if (this.observer !== observer) return;
      for (const { target, isIntersecting } of entries) {
        if (target instanceof HTMLVideoElement) this.visibilityChanged(target, isIntersecting);
      }
    });
    this.observer.observe(video);
  }

  private visibilityChanged(video: HTMLVideoElement, visible: boolean) {
    const url = this.sources.get(video);
    if (!url) return;
    if (!visible) stop(video);
    else if (video.getAttribute("src") !== url) video.src = url;
  }

  hostUpdated() {
    const videos = new Set(this.host.querySelectorAll<HTMLVideoElement>(".printers-timelapses-video"));
    for (const [video, url] of this.sources) {
      if (videos.has(video) && rendered.get(video) === url) continue;
      this.observer?.unobserve(video);
      this.sources.delete(video);
      stop(video);
    }
    for (const video of videos) {
      const url = rendered.get(video);
      if (url && !this.sources.has(video)) this.add(video, url);
    }
  }

  hostDisconnected() {
    this.observer?.disconnect();
    this.observer = undefined;
    for (const video of this.sources.keys()) stop(video);
    this.sources.clear();
  }
}
