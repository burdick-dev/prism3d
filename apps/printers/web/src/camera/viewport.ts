// Match the Workshop's narrow layout and touch-first controls.
const phone = "(width < 720px)";
const touch = "(pointer: coarse)";

export function canFloatCamera(view: Window) {
  return !view.matchMedia(phone).matches && !view.matchMedia(touch).matches;
}

export function watchCameraViewport(view: Window, change: (canFloat: boolean) => void) {
  const queries = [view.matchMedia(phone), view.matchMedia(touch)];
  const update = () => change(!queries.some((query) => query.matches));
  for (const query of queries) query.addEventListener("change", update);
  update();
  return () => {
    for (const query of queries) query.removeEventListener("change", update);
  };
}
