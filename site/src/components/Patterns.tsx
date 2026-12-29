import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import Logo, { BURST, EYE, PUPIL } from "./Logo";
import { t } from "../i18n";

/** Pictures made from the logo. Each one shows what its place on the page is about, and moves while it can be seen. */
function Moving({ name, children }: { name: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [seen, setSeen] = useState(false);
  useEffect(() => {
    const watcher = new IntersectionObserver(([entry]) => setSeen(entry.isIntersecting));
    watcher.observe(ref.current!);
    return () => watcher.disconnect();
  }, []);
  return <div ref={ref} className={`moving ${name} ${seen ? "" : "unseen"}`} aria-hidden="true">{children}</div>;
}

const COLOR = "var(--brand-solid)", DEEP = "var(--brand-dark)", MID = "var(--brand-light)", SOFT = "var(--brand-soft)", PALE = "var(--brand-faint)", WHITE = "#fff", BLACK = "#14171a";
const stroke = (color: string, width = 5) => ({ fill: "none", stroke: color, strokeWidth: width, strokeLinecap: "round", strokeLinejoin: "round" }) as const;
const range = (n: number) => Array.from({ length: n }, (_, i) => i);
const wait = (seconds: number) => ({ animationDelay: `${seconds}s` }) as CSSProperties;

type MarkProps = { x: number; y: number; size: number; fill?: string; ground?: string; className?: string; style?: CSSProperties; blink?: string; look?: [number, number] };

/** The logo around a point, this wide. Its eye has the color of the ground, can blink, and has a pupil if it looks somewhere (each from -1 to 1). */
function Mark({ x, y, size, fill = WHITE, ground = COLOR, className, style, blink, look }: MarkProps) {
  return (
    <g transform={`translate(${x} ${y})`}>
      <g className={className} style={style}>
        <g transform={`scale(${size / 838}) translate(-512 -512)`}>
          <path d={BURST} fill={fill} />
          <g className={`lid ${blink ?? ""}`} style={blink ? style : undefined}>
            <path d={EYE} fill={ground} />
            {look && <circle className="glance" cx={512 + look[0] * 88} cy={512 + look[1] * 34} r={PUPIL} fill={fill} />}
          </g>
        </g>
      </g>
    </g>
  );
}

const Panel = ({ children }: { children: ReactNode }) => (
  <svg viewBox="0 0 420 185" preserveAspectRatio="xMidYMid slice"><path fill={COLOR} d="M0 0h420v185H0z" />{children}</svg>
);

const Large = () => <i><Logo className="whole" /></i>;

/** A large, faint logo that runs from one part of the home page into the next, behind everything. Now and then it blinks. */
export const BigLogo = ({ at }: { at: "start" | "into-features" | "into-good" | "into-about" }) => <Moving name={`big-logo ${at}`}><Large /></Moving>;

/** The same on the other pages, cut off by an edge. */
export const Backdrop = ({ of }: { of: "low" | "left" | "peek" }) => <Moving name={`backdrop ${of}`}><Large /></Moving>;

/** Behind the first and the last thing the home page says: two huge logos that look at the pointer. */
export const TwoLogos = () => <Moving name="two-logos"><i><Logo className="whole looks" /></i><i><Logo className="whole looks" /></i></Moving>;

/** A row of logos between two parts of the page. A blink goes through it from one side to the other. */
export const EyeLine = () => (
  <Moving name="eye-line">{range(27).map((i) => <span key={i} style={{ "--turn": `${i * 0.07}s` } as CSSProperties}><Logo className="whole looks" /></span>)}</Moving>
);

const PAGE = "M-20-26h26l14 14v32a6 6 0 0 1-6 6h-34a6 6 0 0 1-6-6v-40a6 6 0 0 1 6-6z";
/** What is on the pages: a picture, a video, a sound, text, a table, code, an archive, a model, a font. */
const KINDS: ReactNode[] = [
  <path key="picture" d="M-14 14-4 0l7 8 4-4 7 10z" />, <path key="video" d="M-7-6v20l16-10z" />, <path key="sound" d="M-9-2v12M-2-8v24M5-4v16M12 1v6" {...stroke("currentColor", 4)} />,
  <path key="text" d="M-13-6h16M-13 3h26M-13 12h20" {...stroke("currentColor", 4)} />, <path key="table" d="M-13-6h26v20h-26zM-13 4h26M0-6v20" {...stroke("currentColor", 3.5)} />, <path key="code" d="m-6-5-8 9 8 9M6-5l8 9-8 9" {...stroke("currentColor", 4)} />,
  <path key="archive" d="M-3-22h6v5h-6zM3-15h6v5H3zM-3-8h6v5h-6zM-6 2H6v13H-6z" />, <path key="model" d="M0-9 13-2v13L0 18l-13-7V-2zM-13-2 0 5l13-7M0 5v13" {...stroke("currentColor", 3.5)} />, <path key="font" d="M-11 14 0-10l11 24M-7 6H7" {...stroke("currentColor", 4.5)} />,
];

/** About the name: it goes past rows of files, and looks into every one, whatever it is. */
export function LooksAtAll() {
  const across = (i: number) => i * 84 + 56, down = (j: number) => j * 88 + 44;
  return (
    <Moving name="odd-one">
      <svg viewBox="0 0 616 352">
        <path fill={COLOR} d="M0 0h616v352H0z" />
        {range(7).flatMap((i) => [0, 1, 3].map((j) => (
          <g key={`${i} ${j}`} transform={`translate(${across(i)} ${down(j)})`}>
            <g className="read" style={wait((across(i) + 70) / 756 * 3.6)}><path d={PAGE} fill="currentColor" /><g color={COLOR} fill={COLOR}>{KINDS[(i * 2 + j * 5) % KINDS.length]}</g></g>
          </g>
        )))}
        <g className="goes-past"><Mark x={across(3)} y={down(2)} size={112} blink="blinks" look={[0, -0.9]} /></g>
      </svg>
    </Moving>
  );
}

/** Downloads: logos fill up like a progress bar. */
const Filling = () => (
  <Panel>
    {range(9).flatMap((i) => range(4).map((j) => (
      <Mark key={`${i} ${j}`} x={i * 46 + 26} y={j * 44 + 26} size={36} fill="currentColor" className="fill" style={wait(i * 0.28 + ((j * 5 + i * 3) % 4) * 0.07)} />
    )))}
  </Panel>
);

const HEART = [".xxx.xxx.", "xxxxxxxxx", "xxxxxxxxx", ".xxxxxxx.", "..xxxxx..", "...xxx...", "....x...."];

/** Donate: a heart that beats from its middle. */
const Heart = () => (
  <Panel>
    {range(17).flatMap((i) => HEART.map((row, j) => {
      const inside = row[i - 4] === "x", x = i * 25 + 10, y = j * 25 + 18;
      return inside
        ? <Mark key={`${i} ${j}`} x={x} y={y} size={23} className="beat" style={wait(Math.hypot(i - 8, j - 2.5) * 0.06)} />
        : <Mark key={`${i} ${j}`} x={x} y={y} size={11} fill={MID} />;
    }))}
  </Panel>
);

/** Privacy: it closes its eyes, row after row, and leaves them closed for a while. */
const Closing = () => (
  <Panel>{range(4).flatMap((j) => range(9).map((i) => <Mark key={`${i} ${j}`} x={i * 48 + 18} y={j * 46 + 24} size={42} fill={(i + j) % 3 ? SOFT : WHITE} blink="shuts" style={wait(i * 0.09 + j * 0.16)} />))}</Panel>
);

/** A page that is not there: all of them look at the place where one is missing. */
const Missing = () => (
  <Panel>
    {range(7).flatMap((i) => range(3).map((j) => {
      const x = i * 60 + 30, y = j * 58 + 35, right = 270 - x, down = 93 - y, far = Math.hypot(right, down);
      return far > 1 && <Mark key={`${i} ${j}`} x={x} y={y} size={52} fill={(i + j) % 2 ? SOFT : WHITE} look={[right / far, down / far]} blink="blinks" style={wait(((i * 5 + j * 3) % 7) * 0.6)} />;
    }))}
    <circle className="pulse" cx="270" cy="93" r="20" {...stroke(WHITE, 4)} strokeDasharray="9 8" />
  </Panel>
);

const headers = { downloads: Filling, donate: Heart, privacy: Closing, missing: Missing };
export type HeaderPattern = keyof typeof headers;
export function HeaderPicture({ of }: { of: HeaderPattern }) {
  const Picture = headers[of];
  return <Moving name="header-picture"><Picture /></Moving>;
}

const words = { fontWeight: 700, textAnchor: "middle", dominantBaseline: "central" } as const;

/** What each question is about, in the same order: [background, picture]. */
const tiles: [string, ReactNode][] = [
  [COLOR, <>{[0, 3, 5].map((kind, i) => <g key={kind} transform={`translate(${40 + i * 60} 50)`}><g className="hop" style={wait(i * 0.4)}><path d={PAGE} fill={WHITE} /><g color={COLOR} fill={COLOR}>{KINDS[kind]}</g></g></g>)}</>],
  [PALE, <path className="pulse-little" fill={COLOR} d="M20 20h28v28H20zM52 20h28v28H52zM20 52h28v28H20zM52 52h28v28H52z" />],
  [DEEP, <><g className="around"><circle cx="50" cy="50" r="24" {...stroke(SOFT, 9)} /><path d="M50 14v10M50 76v10M14 50h10M76 50h10M24.500 24.500l7 7M68.500 68.500l7 7M24.500 75.500l7-7M68.500 31.500l7-7" {...stroke(SOFT, 9)} /></g><text x="50" y="52" fontSize="24" fill={WHITE} {...words}>R</text></>],
  [MID, <><Mark x={50} y={70} size={42} ground={MID} />{[14, 25, 36].map((r) => <path key={r} d={`M${50 - r} ${50 - r * 0.45}A${r * 1.25} ${r * 1.25} 0 0 1 ${50 + r} ${50 - r * 0.45}`} {...stroke(PALE)} />)}<path className="slash" pathLength={1} d="M20 14 80 84" {...stroke(WHITE, 7)} /></>],
  [WHITE, <><path d="M34 46V34a16 16 0 0 1 32 0v12" {...stroke(SOFT, 8)} /><rect x="22" y="44" width="56" height="42" rx="9" fill={COLOR} /><circle className="pulse" cx="50" cy="65" r="8" fill={WHITE} /></>],
  [PALE, <><rect x="29" y="12" width="42" height="76" rx="9" fill={BLACK} /><path d="M34 20h32v54H34z" fill={PALE} /><path className="hop" d="M36 68l10-16 7 9 4-4 7 11z" fill={COLOR} /></>],
  [COLOR, <g className="press"><Mark x={44} y={46} size={62} /><path d="M54 50v32l8-7 6 13 7-3-6-13h11z" fill={BLACK} stroke={WHITE} strokeWidth="3.500" strokeLinejoin="round" /></g>],
  [BLACK, <><path d="M50 12 84 22v26c0 21-14 34-34 43-20-9-34-22-34-43V22z" fill={SOFT} /><text className="pulse-little" x="50" y="52" fontSize="44" fill={BLACK} {...words}>?</text></>],
  [MID, <><rect className="drop-in" x="38" y="22" width="24" height="24" rx="5" fill={WHITE} /><path d="M22 46h56l-5 40H27z" fill={PALE} /></>],
  [PALE, <><path className="go-up" d="M50 66V26m0 0L34 42m16-16 16 16" {...stroke(COLOR, 9)} /><path d="M24 82h52" {...stroke(COLOR, 9)} /></>],
  [DEEP, <><path d="m20 32 18 18-18 18" {...stroke(SOFT, 8)} /><path className="beam" d="M48 70h28" {...stroke(WHITE, 8)} /></>],
  [COLOR, <><path className="stay-in" d="M94 18h52a12 12 0 0 1 12 12v24a12 12 0 0 1-12 12h-30l-16 15V66h-6a12 12 0 0 1-12-12V30a12 12 0 0 1 12-12z" fill={PALE} /><path className="slash" pathLength={1} d="M100 36h40M100 50h24" {...stroke(COLOR, 6)} /><path d="M184 34h34a12 12 0 0 1 12 12v18a12 12 0 0 1-12 12h-4v13L200 76h-16a12 12 0 0 1-12-12V46a12 12 0 0 1 12-12z" fill={WHITE} /><Mark x={201} y={55} size={34} fill={COLOR} ground={WHITE} /></>],
];

/** What each fact is about, in the same order. */
const factPictures: [string, ReactNode][] = [
  [DEEP, <>{[24, 44, 64].map((y, i) => <path key={y} className="slash" pathLength={1} style={wait(i * 0.12)} d={`M10 ${y + 6}h${[26, 16, 30][i]}`} {...stroke(SOFT, 6)} />)}<Mark x={66} y={50} size={56} ground={DEEP} look={[1, 0]} blink="blinks" /></>],
  [COLOR, <g className="heartbeat"><path d="M50 87C22 68 10 53 10 36a21 21 0 0 1 40-9 21 21 0 0 1 40 9c0 17-12 32-40 51z" fill={WHITE} /><Mark x={50} y={47} size={44} fill={COLOR} ground={WHITE} blink="blinks" /></g>],
  [BLACK, <><path d="M30 26 10 50l20 24M70 26l20 24-20 24" {...stroke(PALE, 7)} /><Mark x={50} y={50} size={40} fill={SOFT} ground={BLACK} blink="blinks" /></>],
  [PALE, <><path d="M50 18H20a8 8 0 0 0-8 8v48a8 8 0 0 0 8 8h30z" fill={WHITE} /><path d="M50 18h30a8 8 0 0 1 8 8v48a8 8 0 0 1-8 8H50z" fill={BLACK} /><Mark x={50} y={50} size={48} ground={WHITE} fill={COLOR} className="half-turn" /></>],
  [MID, <><rect x="10" y="17" width="80" height="54" rx="7" fill={WHITE} /><path d="M50 72v12m-17 0h34" {...stroke(WHITE, 6)} /><Mark x={50} y={44} size={46} fill={COLOR} ground={WHITE} blink="shuts" /></>],
  [PALE, <><circle cx="50" cy="36" r="17" fill={COLOR} /><path d="M18 86a32 27 0 0 1 64 0z" fill={COLOR} /><path className="slash" pathLength={1} d="M18 16 82 88" {...stroke(BLACK, 7)} /></>],
];

export const FactPicture = ({ of }: { of: number }) => {
  const [color, picture] = factPictures[of - 1];
  return <Moving name="fact-picture"><svg viewBox="0 0 100 100"><path fill={color} d="M0 -50h100v200H0z" />{picture}</svg></Moving>;
};

/** Next to the questions: a tile for each, which opens it. The questions themselves do the same for a keyboard. */
export function QuestionTiles({ open, choose }: { open: number; choose: (question: number) => void }) {
  return (
    <Moving name="tiles">
      {tiles.map(([color, picture], i) => (
        <button key={i} type="button" tabIndex={-1} title={t(`q.${i + 1}.q` as Parameters<typeof t>[0])} className={open === i + 1 ? "current" : undefined} style={{ background: color }} onClick={() => choose(i + 1)}>
          <svg viewBox={i === 0 ? "0 0 200 100" : i === tiles.length - 1 ? "0 0 312 100" : "0 0 100 100"}>{picture}</svg>
        </button>
      ))}
    </Moving>
  );
}
