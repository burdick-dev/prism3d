import {
  type CameraBrowser,
  type CameraSocket,
  type CameraTimeout,
  closeCameraSocket,
  type Publish,
  type RelayFailure,
  relayMessage,
} from "./camera-browser";

type PictureSource =
  | { readonly url: URL }
  | { readonly connect: () => CameraSocket; readonly mode: "capped-jpeg" | "continuous-jpeg" };

function relayFailure<Failure extends string>(data: unknown, failure: RelayFailure<Failure> | undefined) {
  if (!failure) return "unreachable";
  const error = relayMessage(data)?.["error"];
  return typeof error === "string" ? (failure(error) ?? "unreachable") : "unreachable";
}

const quietMs = 12000;

/** Play an HTTP image or independent JPEGs, leaving the choice of relay to the caller. */
export function playPictures<Failure extends string = never>(
  image: HTMLImageElement,
  source: PictureSource,
  publish: Publish<Failure>,
  browser: CameraBrowser = globalThis,
  failure?: RelayFailure<Failure>,
) {
  let socket: CameraSocket | undefined;
  let objectUrl: string | undefined;
  let deadline: CameraTimeout | undefined;
  let closed = false;
  const close = () => {
    if (closed) return;
    closed = true;
    browser.clearTimeout(deadline);
    if (socket) closeCameraSocket(socket);
    image.removeEventListener("load", loaded);
    image.removeEventListener("error", unreachable);
    image.removeAttribute("src");
    if (objectUrl) browser.URL.revokeObjectURL(objectUrl);
  };
  const fail = (state: Parameters<typeof publish>[0]) => {
    if (closed) return;
    close();
    publish(state);
  };
  const unreachable = () => fail("unreachable");
  const continuous = "mode" in source && source.mode === "continuous-jpeg";
  const loaded = () => {
    if ("mode" in source && !continuous) {
      browser.clearTimeout(deadline);
      deadline = browser.setTimeout(() => publish("waiting"), quietMs);
    }
    publish("live");
  };
  image.addEventListener("load", loaded);
  image.addEventListener("error", unreachable);
  if ("url" in source) {
    image.src = source.url.href;
    return close;
  }
  try {
    socket = source.connect();
    if (continuous) deadline = browser.setTimeout(unreachable, quietMs);
    socket.onclose = socket.onerror = unreachable;
    socket.onmessage = ({ data }) => {
      if (!(data instanceof ArrayBuffer)) return fail(relayFailure(data, failure));
      if (continuous) {
        browser.clearTimeout(deadline);
        deadline = browser.setTimeout(unreachable, quietMs);
      }
      if (objectUrl) browser.URL.revokeObjectURL(objectUrl);
      objectUrl = browser.URL.createObjectURL(new Blob([data], { type: "image/jpeg" }));
      image.src = objectUrl;
    };
  } catch {
    unreachable();
  }
  return close;
}
