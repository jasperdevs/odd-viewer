import { useEffect, useRef, useState } from "react";
import { Link } from "react-router";
import { useReleases } from "../hooks/useReleases";
import Commands from "../components/Commands";
import EyeWall from "../components/EyeWall";
import FeatureBrowser from "../components/FeatureBrowser";
import FeaturePicture from "../components/FeaturePicture";
import HeroDemo from "../components/HeroDemo";
import { DownloadIcon, GitHubIcon, WindowsIcon } from "../components/Icons";
import { Name } from "../components/Logo";
import { BigLogo, EyeLine, FactPicture, LooksAtAll, QuestionTiles, TwoLogos } from "../components/Patterns";
import { featureText, highlights } from "../data/features";
import speed from "../data/speed.json";
import { isSetup, onWindows } from "../data/systems";
import { repo } from "../components/Layout";
import { linked, start, t } from "../i18n";

const facts = [1, 2, 3, 4, 5, 6] as const;
const speeds = [1, 2, 3, 4] as const;
const questions = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] as const;

/** The answers with a link in them, and where it leads. */
const links: Partial<Record<number, string>> = { 1: `${repo}/blob/main/docs/FEATURES.md`, 12: `${repo}/issues` };

function Answer({ to }: { to: (typeof questions)[number] }) {
  const [before, link, after] = linked(`q.${to}.a`);
  return <p>{before}{link && <a href={links[to]} target="_blank" rel="noopener noreferrer">{link}</a>}{after}</p>;
}

function GetButtons({ href, ready }: { href: string; ready: boolean }) {
  return (
    <div className="get">
      {ready ? <a href={href} className="button primary"><DownloadIcon />{t("home.download")}</a> : <button type="button" className="button primary" disabled>{t("home.soon")}</button>}
      <a href={repo} target="_blank" rel="noopener noreferrer" className="button"><GitHubIcon />GitHub</a>
    </div>
  );
}

export default function Home() {
  const releases = useReleases();
  // Everybody else goes to the page with the downloads, which says what the app needs.
  const installer = onWindows && releases[0]?.assets.find(isSetup);
  const download = installer ? installer.browser_download_url : `${start}downloads/`;

  const [question, setQuestion] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const choose = (n: number) => {
    list.current!.querySelectorAll("details").forEach((item, i) => { item.open = i === n - 1 && !item.open; });
    list.current!.children[n - 1].scrollIntoView({ block: "nearest", behavior: "smooth" });
  };

  // Each heading blinks once, when it is well in view.
  useEffect(() => {
    const watch = new IntersectionObserver((entries) => {
      for (const { isIntersecting, target } of entries) {
        if (!isIntersecting) continue;
        target.classList.add("blinking");
        watch.unobserve(target);
      }
    }, { rootMargin: "0px 0px -22% 0px", threshold: 1 });
    document.querySelectorAll(".section h2").forEach((heading) => watch.observe(heading));
    return () => watch.disconnect();
  }, []);

  return (
    <>
      <HeroDemo>
        <div className="hero-name"><Name /></div>
        <h1>{t("home.tagline")}</h1>
        <p>{t("home.desc")}</p>
        <GetButtons href={download} ready={releases.length > 0} />
        <p className="systems"><Link to="/downloads/"><WindowsIcon />Windows</Link></p>
      </HeroDemo>

      <section className="wrap highlights">
        {highlights.map((feature) => (
          <article key={feature.id}>
            <FeaturePicture feature={feature} />
            <div>
              <h2>{featureText(feature, "t")}</h2>
              <p>{featureText(feature, "d")}</p>
            </div>
          </article>
        ))}
        <BigLogo at="start" />
        <BigLogo at="into-features" />
      </section>

      <div className="band">
        <section className="wrap section">
          <h2>{t("home.everything")}</h2>
          <FeatureBrowser />
        </section>
      </div>

      <section className="wrap section">
        <BigLogo at="into-good" />
        <h2>{t("home.good")}</h2>
        <dl className="facts">
          {facts.map((n) => (
            <div key={n}>
              <FactPicture of={n} />
              <dt>{t(`fact.${n}.t`)}</dt>
              <dd>{t(`fact.${n}.d`)}</dd>
            </div>
          ))}
        </dl>
        <h3 className="how-fast">{t("speed.t")}</h3>
        <dl className="amounts">
          {speeds.map((n) => <div key={n}><dt>{t(`speed.${n}`)}</dt><dd>{speed[n - 1]}</dd></div>)}
        </dl>
        <p className="quiet">{t("speed.how")} <a href={`${repo}/blob/main/docs-internal/SPEED.md`} target="_blank" rel="noopener noreferrer">{t("speed.more")}</a></p>
      </section>

      <section className="wrap section terminal">
        <div>
          <h2>{t("terminal.t")}</h2>
          <p>{t("terminal.d")}</p>
        </div>
        <Commands />
      </section>

      <EyeLine />

      <section className="wrap section about">
        <BigLogo at="into-about" />
        <div>
          <h2>{t("about.t")}</h2>
          <p>{t("about.1")}</p>
        </div>
        <LooksAtAll />
      </section>

      <section className="wrap section split">
        <div>
          <h2>{t("home.questions")}</h2>
          <QuestionTiles open={question} choose={choose} />
        </div>
        <div ref={list} className="questions">
          {questions.map((n) => (
            <details key={n} onToggle={(e) => { const { open } = e.currentTarget; setQuestion((now) => (open ? n : now === n ? 0 : now)); }}>
              <summary>{t(`q.${n}.q`)}</summary>
              <Answer to={n} />
            </details>
          ))}
        </div>
      </section>

      <section className="last on-color">
        <TwoLogos />
        <EyeWall />
        <div>
          <h2>{t("home.first")}</h2>
          <GetButtons href={download} ready={releases.length > 0} />
        </div>
      </section>
    </>
  );
}
