/** Published styles cannot declare global keyframes. Tie the moving segment to its DOM lifetime. */
export class PreparationMotion {
  private segment: Element | undefined;
  private preference: MediaQueryList | undefined;
  private animation: Animation | undefined;

  readonly bind = (segment: Element | undefined) => {
    this.preference?.removeEventListener("change", this.adjust);
    this.segment = segment;
    this.preference = segment?.ownerDocument.defaultView?.matchMedia("(prefers-reduced-motion: no-preference)");
    this.preference?.addEventListener("change", this.adjust);
    this.adjust();
  };

  private readonly adjust = () => {
    this.animation?.cancel();
    this.animation = undefined;
    if (!this.segment?.animate || !this.preference?.matches) return;
    const animation = this.segment.animate([{ marginLeft: "0%" }, { marginLeft: "78%" }], {
      duration: 1_600,
      easing: "ease-in-out",
      iterations: Infinity,
      direction: "alternate",
    });
    this.animation = animation;
    // Canceling the segment rejects this promise.
    void animation.finished.catch(() => undefined);
  };
}
