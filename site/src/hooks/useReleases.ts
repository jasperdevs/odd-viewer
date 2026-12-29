import { useState, useEffect } from "react";
import saved from "../data/releases.json";
import { isPortable, isSetup } from "../data/systems";

export interface ReleaseAsset {
  name: string;
  browser_download_url: string;
  size: number;
}

export interface Release {
  id: number;
  tag_name: string;
  published_at: string;
  body: string;
  html_url: string;
  assets: ReleaseAsset[];
}

/** Only versions of the app that can be downloaded. The release "libs-1" has nothing but libraries for building it. */
const ofTheApp = (all: (Release & { prerelease?: boolean })[]) => all.filter((release) => !release.prerelease && /^v\d/.test(release.tag_name) && release.assets.some((asset) => isSetup(asset) || isPortable(asset)));

/** The releases on GitHub. It answers each visitor only so often per hour: then these are the ones saved with the website. */
export function useReleases() {
  const [releases, setReleases] = useState<Release[]>(() => ofTheApp(saved));

  useEffect(() => {
    fetch("https://api.github.com/repos/jasperdevs/odd-viewer/releases?per_page=20", { signal: AbortSignal.timeout(4000) })
      .then((res) => res.json())
      .then((data) => { if (Array.isArray(data) && data.length) setReleases(ofTheApp(data)); })
      .catch(() => {});
  }, []);

  return releases;
}
