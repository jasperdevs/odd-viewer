/** Every logo with the class "looks" looks at the pointer while it moves. How far to each side is in --look-x and --look-y, from -1 to 1. */
export function lookAtPointer() {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const page = document.documentElement;
  let x = 0, y = 0, frame = 0, rest = 0;
  const look = () => {
    frame = 0;
    const places = [...document.querySelectorAll<SVGElement>(".looks")].map((logo) => ({ logo, box: logo.getBoundingClientRect() }));
    for (const { logo, box } of places) {
      if (box.bottom < 0 || box.top > innerHeight) continue;
      // In the name the eye is at the left.
      const wide = box.width > box.height * 2, right = x - (wide ? box.left + box.height / 2 : box.left + box.width / 2), down = y - (box.top + box.height / 2);
      const far = Math.max(Math.hypot(right, down), box.height / 2, 1);
      logo.style.setProperty("--look-x", (right / far).toFixed(3));
      logo.style.setProperty("--look-y", (down / far).toFixed(3));
    }
    page.classList.add("looking");
  };
  const move = (event: PointerEvent) => {
    if (event.pointerType === "touch" || page.classList.contains("paused")) return;
    ({ clientX: x, clientY: y } = event);
    frame ||= requestAnimationFrame(look);
    clearTimeout(rest);
    rest = window.setTimeout(() => page.classList.remove("looking"), 2500);
  };
  addEventListener("pointermove", move, { passive: true });
  return () => { removeEventListener("pointermove", move); cancelAnimationFrame(frame); clearTimeout(rest); page.classList.remove("looking"); };
}
