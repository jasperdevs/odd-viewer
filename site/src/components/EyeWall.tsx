import { useEffect, useRef } from "react";
import { BURST, EYE, PUPIL } from "./Logo";
import { usePlayback } from "./Playback";

type Watcher = { x: number; y: number; pale: boolean; lookX: number; lookY: number; blinkAt: number };
const BLINK = 260;

/** A wall of logos that look at the pointer. Until there is one, they look at the button. */
export default function EyeWall() {
  const ref = useRef<HTMLCanvasElement>(null);
  const { playing } = usePlayback();

  useEffect(() => {
    const canvas = ref.current!, section = canvas.parentElement!, g = canvas.getContext("2d")!;
    const burst = new Path2D(BURST), eye = new Path2D(EYE);
    const color = (name: string) => getComputedStyle(section).getPropertyValue(name);
    const solid = color("--brand-solid"), pale = color("--brand-pale");
    let watchers: Watcher[] = [], size = 0, sharp = 1, frame = 0, seen = false, pointer: { x: number; y: number } | null = null;

    const draw = (now: number) => {
      const box = canvas.getBoundingClientRect(), button = section.querySelector(".get")!.getBoundingClientRect();
      const at = pointer ?? { x: button.left + button.width / 2, y: button.top + button.height / 2 };
      g.setTransform(1, 0, 0, 1, 0, 0);
      g.clearRect(0, 0, canvas.width, canvas.height);
      const scale = (size * sharp) / 1024;
      for (const one of watchers) {
        const right = at.x - box.left - one.x, down = at.y - box.top - one.y, far = Math.max(Math.hypot(right, down), size / 3), ease = playing ? 0.16 : 1;
        one.lookX += (right / far - one.lookX) * ease;
        one.lookY += (down / far - one.lookY) * ease;
        if (now > one.blinkAt + BLINK) one.blinkAt = now + 1500 + Math.random() * 9000;
        const open = playing && now > one.blinkAt ? Math.abs(1 - (2 * (now - one.blinkAt)) / BLINK) : 1;
        const fill = one.pale ? pale : "#fff";
        g.setTransform(scale, 0, 0, scale, one.x * sharp, one.y * sharp);
        g.translate(-512, -512);
        g.fillStyle = fill;
        g.fill(burst);
        g.translate(0, 512 * (1 - open));
        g.scale(1, Math.max(open, 0.04));
        g.fillStyle = solid;
        g.fill(eye);
        g.fillStyle = fill;
        g.beginPath();
        g.arc(512 + one.lookX * 88, 512 + one.lookY * 34, PUPIL, 0, Math.PI * 2);
        g.fill();
      }
    };
    const run = (now: number) => {
      draw(now);
      frame = seen && playing ? requestAnimationFrame(run) : 0;
    };
    const fit = () => {
      const { clientWidth: width, clientHeight: height } = canvas;
      sharp = Math.min(devicePixelRatio, 2);
      canvas.width = width * sharp;
      canvas.height = height * sharp;
      size = width < 700 ? 62 : 104;
      const across = size * 0.98, down = size * 0.86, columns = Math.ceil(width / across) + 1, rows = Math.floor(height / down);
      watchers = Array.from({ length: rows * columns }, (_, i) => {
        const row = Math.floor(i / columns), column = i % columns;
        return {
          x: width / 2 + (column - (columns - 1) / 2 + (row % 2 ? 0.5 : 0)) * across, y: height - (row + 0.42) * down,
          pale: (column + row * 2) % 3 === 0, lookX: 0, lookY: 0, blinkAt: performance.now() + Math.random() * 6000,
        };
      });
      draw(performance.now());
    };
    const move = (event: PointerEvent) => { pointer = { x: event.clientX, y: event.clientY }; };
    const watch = new IntersectionObserver(([entry]) => {
      seen = entry.isIntersecting;
      if (seen && playing && !frame) frame = requestAnimationFrame(run);
    });
    const sizes = new ResizeObserver(fit);
    sizes.observe(canvas);
    watch.observe(canvas);
    addEventListener("pointermove", move, { passive: true });
    return () => { cancelAnimationFrame(frame); watch.disconnect(); sizes.disconnect(); removeEventListener("pointermove", move); };
  }, [playing]);

  return <canvas ref={ref} className="eye-wall" aria-hidden="true" />;
}
