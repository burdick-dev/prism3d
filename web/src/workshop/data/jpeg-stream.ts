import type { Camera } from "./camera";
import { type FeedState, failedAs, openSocket } from "./camera-stream";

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
  const socket = openSocket(printerId, buddy, fps);
  if (!socket) {
    onState("unreachable");
    return () => {};
  }
  let url: string | undefined;
  // Only USB guarantees a steady JPEG cadence. The H.264 relay checks
  // upstream liveness including delta frames which this viewer never sees.
  const watchdog = () => (usb ? setTimeout(fail, 12000) : undefined);
  let deadline = watchdog();

  const stop = () => {
    clearTimeout(deadline);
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
    clearTimeout(deadline);
    deadline = watchdog();
    if (url) URL.revokeObjectURL(url);
    url = URL.createObjectURL(new Blob([data], { type: "image/jpeg" }));
    image.src = url;
  };
  return stop;
}
