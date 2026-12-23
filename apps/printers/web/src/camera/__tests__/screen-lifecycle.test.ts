import { expect, test } from "bun:test";
import { CameraScreen } from "../full-screen";

function fixture() {
  const surface = document.createElement("section");
  const opener = document.createElement("button");
  surface.append(opener);
  document.body.append(surface);
  let current: HTMLElement | null = null;
  const transition = (node: HTMLElement | null) => {
    current = node;
    document.dispatchEvent(new Event("fullscreenchange"));
  };
  const api = {
    current: () => current,
    supports: () => true,
    request: async (node: HTMLElement) => {
      transition(node);
      return true;
    },
    exit: async () => transition(null),
  };
  const stop = () => surface.remove();
  return { surface, opener, api, stop };
}

test("native fullscreen tracks browser transitions and restores focus on exit", async () => {
  const { surface, opener, api, stop } = fixture();
  const screen = new CameraScreen(() => {}, api);
  try {
    await screen.toggle(opener, true);
    expect(screen.full).toBe(false);
    screen.attach(surface);
    await screen.toggle(opener, true);
    expect(screen.full).toBe(true);
    expect(surface.hasAttribute("data-camera-fullscreen")).toBe(false);
    opener.blur();
    await screen.toggle(opener, true);
    expect(api.current()).toBeNull();
    expect(screen.full).toBe(false);
    expect(document.activeElement).toBe(opener);
  } finally {
    screen.detach();
    stop();
  }
});

test("an accepted native request does not reopen a surface that was detached while it waited", async () => {
  const { surface, opener, api, stop } = fixture();
  const reply = Promise.withResolvers<void>();
  const screen = new CameraScreen(() => {}, {
    ...api,
    request: async (node) => {
      await reply.promise;
      return api.request(node);
    },
  });
  try {
    screen.attach(surface);
    const pending = screen.toggle(opener, true);
    screen.detach();
    reply.resolve();
    await pending;
    expect(api.current()).toBeNull();
    expect(screen.full).toBe(false);
  } finally {
    screen.detach();
    stop();
  }
});

test("a fallback locks scrolling only until its button exits it", async () => {
  const { surface, opener, api, stop } = fixture();
  const screen = new CameraScreen(() => {}, { ...api, request: async () => false });
  const root = document.documentElement;
  try {
    root.style.setProperty("overflow", "clip", "important");
    screen.attach(surface);
    await screen.toggle(opener, true);
    expect(root.style.overflow).toBe("hidden");
    await screen.toggle(opener, true);
    expect(screen.full).toBe(false);
    expect(root.style.overflow).toBe("clip");
    expect(root.style.getPropertyPriority("overflow")).toBe("important");
  } finally {
    screen.detach();
    root.style.removeProperty("overflow");
    stop();
  }
});

test("browser refusal to exit keeps the native state until its browser event", async () => {
  const { surface, opener, api, stop } = fixture();
  const screen = new CameraScreen(() => {}, {
    ...api,
    exit: async () => {
      throw new DOMException("Still fullscreen", "InvalidStateError");
    },
  });
  try {
    screen.attach(surface);
    await screen.toggle(opener, false);
    await screen.toggle(opener, false);
    expect(screen.full).toBe(true);
    await api.exit();
    expect(screen.full).toBe(false);
  } finally {
    screen.detach();
    stop();
  }
});
