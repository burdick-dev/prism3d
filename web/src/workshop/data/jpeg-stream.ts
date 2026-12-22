import type { Camera } from "./camera";
import { type FeedState, failedAs, openSocket } from "./camera-stream";

const FRAME_SILENCE_MS = 12000;

function failure(data: unknown) {
  try {
    return failedAs(JSON.parse(String(data))?.error);
  } catch {
    return "unreachable";
  }
}

/** USB and capped H.264 feeds carry independent JPEGs. Clear the last
 * frame when the relay closes, even if the image already loaded. */
export function playJpeg(
  printerId: string,
  image: HTMLImageElement,
  onState: (state: FeedState) => void,
  { fps, buddy, usb }: { fps: number; buddy?: Camera["buddy"]; usb: boolean },
) {
  return playPictures(openSocket(printerId, buddy, fps), image, onState, usb);
}

export function playPictures(
  socket: WebSocket | null,
  image: HTMLImageElement,
  onState: (state: FeedState) => void,
  continuous: boolean,
) {
  if (!socket) {
    onState("unreachable");
    return () => {};
  }
  let url: string | undefined;
  let deadline = continuous ? setTimeout(fail, FRAME_SILENCE_MS) : undefined;

  function loaded() {
    // H.264 delta frames can keep the relay healthy without updating the picture.
    if (!continuous) {
      clearTimeout(deadline);
      deadline = setTimeout(() => onState("waiting"), FRAME_SILENCE_MS);
    }
    onState("live");
  }
  image.addEventListener("load", loaded);

  const stop = () => {
    clearTimeout(deadline);
    image.removeEventListener("load", loaded);
    socket.onmessage = null;
    socket.onclose = null;
    socket.close();
    image.removeAttribute("src");
    if (url) URL.revokeObjectURL(url);
    url = undefined;
  };
  function fail(state: FeedState = "unreachable") {
    stop();
    onState(state);
  }
  socket.onclose = () => fail();
  socket.onmessage = ({ data }) => {
    if (!(data instanceof ArrayBuffer)) return fail(failure(data));
    if (continuous) {
      clearTimeout(deadline);
      deadline = setTimeout(fail, FRAME_SILENCE_MS);
    }
    if (url) URL.revokeObjectURL(url);
    url = URL.createObjectURL(new Blob([data], { type: "image/jpeg" }));
    image.src = url;
  };
  return stop;
}
