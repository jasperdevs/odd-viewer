import { useEffect, useRef, useState } from "react";
import { Link, NavLink, Outlet, useLocation } from "react-router";
import { GitHubIcon } from "./Icons";
import Logo, { Name } from "./Logo";
import { lookAtPointer } from "./look";
import { usePlayback } from "./Playback";
import { t, type Key } from "../i18n";

const titles: Record<string, Key> = { "/downloads": "nav.downloads", "/donate": "nav.donate", "/privacy": "foot.privacy" };
export const repo = "https://github.com/jasperdevs/odd-viewer";

function Brand() {
  return (
    <Link to="/" className="brand" aria-label={t("nav.home")}>
      <Logo />
      <Name />
    </Link>
  );
}

export default function Layout() {
  const pathname = useLocation().pathname.replace(/(.)\/$/, "$1");
  const main = useRef<HTMLElement>(null);
  const { playing, toggle } = usePlayback();
  const [scrolled, setScrolled] = useState(window.scrollY > 8);

  useEffect(() => {
    const look = () => setScrolled(window.scrollY > 8);
    window.addEventListener("scroll", look, { passive: true });
    return () => window.removeEventListener("scroll", look);
  }, []);

  useEffect(lookAtPointer, []);

  useEffect(() => {
    const title = titles[pathname];
    document.title = pathname === "/" ? t("meta.title") : `${title ? t(title) : "404"} - OddViewer`;
  }, [pathname]);

  return (
    <>
      <button type="button" className="skip" onClick={() => main.current?.focus()}>{t("nav.skip")}</button>

      {/* The home page starts with color that goes all the way up. */}
      <header className={`nav ${pathname === "/" ? "over" : ""} ${scrolled ? "scrolled" : ""}`}>
        <div className="wrap">
          <Brand />
          <nav aria-label={t("nav.primary")}>
            <NavLink to="/downloads/">{t("nav.downloads")}</NavLink>
            <NavLink to="/donate/">{t("nav.donate")}</NavLink>
            <a href={repo} target="_blank" rel="noopener noreferrer" aria-label="GitHub"><GitHubIcon /></a>
          </nav>
        </div>
      </header>

      <main ref={main} tabIndex={-1}>
        <Outlet />
      </main>

      <footer className="footer">
        <div className="wrap">
          <div>
            <Brand />
            <span>{t("foot.license")}</span>
          </div>
          <div>
            <a href="https://jasperdevs.github.io/odd-suite/">{t("foot.suite")}</a>
            <a href={repo} target="_blank" rel="noopener noreferrer">GitHub</a>
            <a href={`${repo}/releases`} target="_blank" rel="noopener noreferrer">{t("foot.changelog")}</a>
            <Link to="/privacy/">{t("foot.privacy")}</Link>
            <button type="button" onClick={toggle}>{t(playing ? "foot.still" : "foot.move")}</button>
          </div>
        </div>
      </footer>
    </>
  );
}
