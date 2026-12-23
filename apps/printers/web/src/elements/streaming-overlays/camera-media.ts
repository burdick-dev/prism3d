export type FrameState = "connecting" | "live" | "waiting" | "unreachable" | "unplayable";
export type Publish = (state: FrameState) => void;

export type CameraSocket = Pick<WebSocket, "binaryType" | "close" | "onmessage" | "onerror" | "onclose">;
export type CameraTimeout = ReturnType<typeof setTimeout> | number;

export interface CameraBrowser {
  readonly WebSocket: new (url: URL) => CameraSocket;
  readonly window: object;
  readonly MediaSource?: typeof MediaSource;
  readonly URL: Pick<typeof URL, "createObjectURL" | "revokeObjectURL">;
  setTimeout(callback: () => void, delay?: number): CameraTimeout;
  clearTimeout(timeout?: CameraTimeout): void;
}

export function openCameraSocket(browser: CameraBrowser, url: URL) {
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  const socket = new browser.WebSocket(url);
  socket.binaryType = "arraybuffer";
  return socket;
}

export function cameraPicture(media: HTMLElement) {
  media.className = "printers-streaming-overlays-picture";
  return media;
}
