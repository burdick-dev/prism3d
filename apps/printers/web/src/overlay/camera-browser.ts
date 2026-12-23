export type FrameState = "connecting" | "live" | "waiting" | "unreachable" | "unplayable";
export type Publish<Failure extends string = never> = (state: FrameState | Failure) => void;
export type RelayFailure<Failure extends string> = (code: string) => Failure | undefined;

export type CameraSocket = Pick<
  WebSocket,
  "binaryType" | "close" | "onmessage" | "onerror" | "onclose" | "onopen" | "send"
>;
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

export function closeCameraSocket(socket: CameraSocket) {
  socket.onopen = socket.onmessage = socket.onclose = socket.onerror = null;
  socket.close();
}

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

export function relayMessage(data: unknown): Record<string, unknown> | undefined {
  if (typeof data !== "string") return;
  try {
    const value: unknown = JSON.parse(data);
    return object(value) ? value : undefined;
  } catch {
    // A malformed relay message has no interpretable fields.
    return undefined;
  }
}

export type CameraOrientation = {
  readonly rotation: number;
  readonly flip_horizontal: boolean;
  readonly flip_vertical: boolean;
};

export function orientCamera(host: HTMLElement, orientation?: CameraOrientation, override?: number) {
  const rotation = override ?? orientation?.rotation ?? 0;
  const sideways = rotation % 180 !== 0;
  host.style.setProperty(
    "--overlay-camera-rotate",
    `rotate(${rotation}deg) scale(${orientation?.flip_horizontal ? -1 : 1}, ${orientation?.flip_vertical ? -1 : 1})`,
  );
  host.style.setProperty("--overlay-camera-width", sideways ? "100cqh" : "100%");
  host.style.setProperty("--overlay-camera-height", sideways ? "100cqw" : "100%");
}
