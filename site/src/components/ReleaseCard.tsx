import type { Release, ReleaseAsset } from "../hooks/useReleases";
import { DownloadIcon, WindowsIcon } from "./Icons";
import { isPortable, isSetup, onWindows } from "../data/systems";
import { language, t } from "../i18n";

const megabytes = (bytes: number) => `${(bytes / 1e6).toLocaleString(language, { maximumFractionDigits: 1 })} MB`;

function Download({ asset, recommended }: { asset: ReleaseAsset; recommended: boolean }) {
  const label = t(isSetup(asset) ? "dl.installer" : "dl.portable");
  return (
    <li>
      <span>{label} <small dir="ltr">{megabytes(asset.size)}</small> {recommended && <small>{t("dl.recommended")}</small>}</span>
      <a href={asset.browser_download_url} className={`button ${recommended ? "primary" : ""}`} aria-label={`${t("home.download")}: ${label}`}><DownloadIcon />{t("home.download")}</a>
    </li>
  );
}

const escapeHtml = (text: string) =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#039;");

/** The few kinds of formatting the release notes use. */
function toHtml(notes: string) {
  return escapeHtml(notes)
    .replace(/^#{1,3} (.+)$/gm, "<h3>$1</h3>")
    .replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>")
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/^[*-] (.+)$/gm, "<li>$1</li>")
    .replace(/(<li>.*<\/li>\r?\n?)+/g, (items) => `<ul>${items}</ul>`)
    .replace(/\[([^\]]+)\]\((https?:\/\/[^)]+)\)/g, '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>')
    .split("\n")
    .map((line) => (!line.trim() || /^<\/?(h3|ul|li)/.test(line.trim()) ? line : `<p>${line.trim()}</p>`))
    .join("\n");
}

export default function ReleaseCard({ release, latest }: { release: Release; latest: boolean }) {
  const changes = (release.body ?? "").trim();
  const date = new Date(release.published_at).toLocaleDateString(language, { year: "numeric", month: "long", day: "numeric" });

  return (
    <article className="release">
      <h2>
        <span dir="ltr">{release.tag_name}</span> {latest && <small className="tag">{t("dl.latest")}</small>} <small>{date}</small>
      </h2>
      <section>
        <h3><WindowsIcon />Windows</h3>
        {latest && <p className="quiet">{t("dl.windows")} {t("dl.warn")} {t("dl.zip")}</p>}
        <ul className="downloads">
          {[...release.assets.filter(isSetup), ...release.assets.filter(isPortable)].map((asset) => <Download key={asset.name} asset={asset} recommended={onWindows && isSetup(asset)} />)}
        </ul>
      </section>
      <ul className="downloads">
        <li>
          <span>{t("dl.source")}</span>
          <a href={release.html_url} target="_blank" rel="noopener noreferrer" className="button">{t("dl.viewGithub")}</a>
        </li>
      </ul>
      {changes && (
        <details>
          <summary>{t("dl.changed")}</summary>
          <div className="notes" lang="en" dir="ltr" dangerouslySetInnerHTML={{ __html: toHtml(changes) }} />
        </details>
      )}
    </article>
  );
}
