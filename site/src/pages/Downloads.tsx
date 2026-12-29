import { useState } from "react";
import { PageHeader } from "../components/Page";
import { WindowsIcon } from "../components/Icons";
import ReleaseCard from "../components/ReleaseCard";
import { useReleases } from "../hooks/useReleases";
import { t } from "../i18n";

const PAGE_SIZE = 5;

/** What the page says until there is something to download. */
function Soon() {
  return (
    <article className="release">
      <h2>{t("dl.soon")}</h2>
      <p>{t("dl.soon.d")}</p>
      <section>
        <h3><WindowsIcon />Windows</h3>
        <p className="quiet">{t("dl.windows")}</p>
      </section>
    </article>
  );
}

export default function Downloads() {
  const releases = useReleases();
  const [shown, setShown] = useState(1);

  return (
    <div className="wrap">
      <PageHeader pattern="downloads" title={t("nav.downloads")}>{t("dl.intro")}</PageHeader>
      <img className="all-three" src={`${import.meta.env.BASE_URL}assets/site/all-three.webp`} alt={t("dl.three")} width={2400} height={1240} fetchPriority="high" decoding="async" />

      {releases.length === 0 ? <Soon /> : releases.slice(0, shown).map((release, i) => <ReleaseCard key={release.id} release={release} latest={i === 0} />)}

      {releases.length > shown && (
        <button type="button" className="button" onClick={() => setShown((n) => n + PAGE_SIZE)}>{t(shown === 1 ? "dl.older" : "dl.more")}</button>
      )}
    </div>
  );
}
