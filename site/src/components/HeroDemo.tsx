import { useEffect, useRef, useState, type ReactNode } from "react";
import { OpenIcon } from "./Icons";
import OwnFiles from "./OwnFiles";
import { PlaybackButton, usePlayback } from "./Playback";
import { TwoLogos } from "./Patterns";
import { t } from "../i18n";

const files = `${import.meta.env.BASE_URL}assets/site/demo-`;

/** The step each picture belongs to, how long it is shown in seconds, and whether the right arrow is pressed at its end. */
const film: { step: 1 | 2 | 3; long: number; press?: boolean }[] = [
  { step: 1, long: 2.2, press: true },
  { step: 2, long: 2 },
  { step: 3, long: 2.4 },
  { step: 3, long: 2.4 },
  { step: 3, long: 2.6 },
];

/** What it is, and the app at work below, in pictures of its real window. Files that are dropped on the page open there. */
export default function HeroDemo({ children }: { children: ReactNode }) {
  const { playing, toggle } = usePlayback();
  const [now, setNow] = useState(0);
  const [pressed, setPressed] = useState(false);
  const [own, setOwn] = useState<{ files: File[]; id: number }>();
  const [over, setOver] = useState(false);
  const screen = useRef<HTMLDivElement>(null), input = useRef<HTMLInputElement>(null), button = useRef<HTMLButtonElement>(null);
  const scene = film[now];
  const runs = playing && !own;

  useEffect(() => {
    if (!runs) return;
    const press = scene.press ? setTimeout(() => setPressed(true), scene.long * 1000 - 260) : 0;
    const next = setTimeout(() => { setPressed(false); setNow((now + 1) % film.length); }, scene.long * 1000);
    return () => { clearTimeout(press); clearTimeout(next); setPressed(false); };
  }, [runs, now, scene]);

  const open = (list: FileList) => { if (list.length) setOwn({ files: [...list], id: Date.now() }); };

  useEffect(() => {
    const drag = (event: DragEvent) => {
      if (!event.dataTransfer?.types.includes("Files")) return;
      event.preventDefault();
      setOver(event.type === "dragover");
      if (event.type !== "drop") return;
      open(event.dataTransfer.files);
      screen.current!.scrollIntoView({ block: "center", behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
    };
    const leave = (event: DragEvent) => { if (!event.relatedTarget) setOver(false); };
    addEventListener("dragover", drag);
    addEventListener("drop", drag);
    addEventListener("dragleave", leave);
    return () => { removeEventListener("dragover", drag); removeEventListener("drop", drag); removeEventListener("dragleave", leave); };
  }, []);

  return (
    <section className="desktop-scene">
      <TwoLogos />
      <div className="desktop-text on-color">{children}</div>
      <div ref={screen} className="desktop-screen">
        <div className={over ? "demo over" : "demo"}>
          {own ? <OwnFiles key={own.id} files={own.files} close={() => { setOwn(undefined); button.current!.focus(); }} /> : (
            <>
              <div role="img" aria-label={t("demo.about")}>
                {film.map((_, i) => <img key={i} className={i === now ? "shown" : undefined} src={`${files}${i + 1}.webp`} alt="" width={1880} height={1360} fetchPriority={i ? "low" : "high"} decoding="async" />)}
              </div>
              {runs && scene.press && <span className={pressed ? "arrow-key down" : "arrow-key"} aria-hidden="true">→</span>}
              <PlaybackButton playing={playing} toggle={toggle} about={t("demo.about")} />
            </>
          )}
        </div>
      </div>
      <ol className="how-to">
        {([1, 2, 3] as const).map((step) => <li key={step} className={!own && scene.step === step ? "now" : undefined}><b>{step}</b>{t(`demo.${step}`)}</li>)}
      </ol>
      <div className="try on-color">
        <button ref={button} type="button" className="button" onClick={() => input.current!.click()}><OpenIcon />{t("try.open")}</button>
        <input ref={input} type="file" multiple hidden onChange={(event) => { open(event.target.files!); event.target.value = ""; }} />
        <p>{t("try.note")}</p>
      </div>
    </section>
  );
}
