import { useId, type ReactNode } from "react";
import tile from "../../../assets/oddviewer.svg?raw";
import wordmark from "../../../assets/oddviewer-name.svg?raw";

const paths = (svg: string) => [...svg.matchAll(/ d="([^"]+)"/g)].map((path) => path[1]);
/** The outline of the logo, and the eye that is cut out of it. */
const parts = (d: string) => { const at = d.indexOf("M", 1); return [d.slice(0, at), d.slice(at)]; };

/** In a square of 1024, with the eye in the middle. */
export const [BURST, EYE] = parts(paths(tile)[0]);
export const PUPIL = 74;

// The family's script writes the name with its font: https://github.com/jasperdevs/odd-suite/blob/main/font/wordmark.py
const box = /viewBox="([^"]+)"/.exec(wordmark)![1];
const [mark, letters] = paths(wordmark);
const [nameBurst, nameEye] = parts(mark);
const place = /transform="([^"]+)"/.exec(wordmark)![1];
const corners = [...nameEye.matchAll(/(-?[\d.]+) (-?[\d.]+)/g)].map(([, x, y]) => [+x, +y]);
const middle = (n: 0 | 1) => (Math.min(...corners.map((c) => c[n])) + Math.max(...corners.map((c) => c[n]))) / 2;
const [eyeX, eyeY] = [middle(0), middle(1)];

/** The logo in one color with a real hole, so that the eye can blink, and look at the pointer (look.ts) on any ground. */
function Living({ burst, eye, x, y, children, ...svg }: { burst: string; eye: string; x: number; y: number; children?: ReactNode; viewBox: string; className?: string; role?: "img"; "aria-label"?: string }) {
  const id = useId();
  return (
    <svg fill="currentColor" aria-hidden={svg.role ? undefined : true} {...svg}>
      <mask id={id} maskUnits="userSpaceOnUse" x="-1000" y="-1000" width="3000" height="3000">
        <path d="M-1000-1000h3000v3000h-3000z" fill="#fff" />
        <g className="eye"><path d={eye} fill="#000" /><circle className="pupil" cx={x} cy={y} r={PUPIL} fill="#fff" /></g>
      </mask>
      <path className="mark" d={burst} mask={`url(#${id})`} />
      {children}
    </svg>
  );
}

/** The name in the letters of the family. The logo is its O. */
export const Name = () => (
  <Living className="name looks" viewBox={box} role="img" aria-label="OddViewer" burst={nameBurst} eye={nameEye} x={eyeX} y={eyeY}>
    <path transform={place} d={letters} />
  </Living>
);

/** The logo alone, in the color of the text around it. */
export default function Logo({ className = "logo" }: { className?: string }) {
  return <Living className={className} viewBox="93 157 838 710" burst={BURST} eye={EYE} x={512} y={512} />;
}
