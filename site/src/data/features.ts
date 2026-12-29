import { t, type Key } from "../i18n";
import films from "./films.json";

/** Each has a picture with its id as the name, and "ms" is how long it takes if it moves. */
export type Feature = { id: string; ms?: number };

/** pictures.py writes this length for a picture with only one frame. */
const STILL = 2000;
const feature = (id: string): Feature => {
  const ms = (films as Record<string, number>)[id];
  return { id, ms: ms > STILL ? ms : undefined };
};
const group = (name: Key, ...ids: string[]) => ({ name, features: ids.map(feature) });

export const featureGroups = [
  group("g.watch", "photos", "zoom", "details", "video"),
  group("g.read", "pdf", "document", "code", "table"),
  group("g.inside", "zip", "model", "font", "bytes"),
  group("g.yours", "settings"),
];

export const highlights = ["photos", "video", "pdf", "bytes"].map(feature);

/** How long the slideshow stays on a feature, in milliseconds. A longer film is shown to its end. */
export const showFor = ({ ms = 0 }: Feature) => Math.max(ms, 5000);

/** Its picture, which stands still for those who don't want anything to move. */
export const pictureOf = ({ id, ms }: Feature, playing: boolean) => `${import.meta.env.BASE_URL}assets/site/${id}${ms && !playing ? "-still" : ""}.webp`;

/** A feature's title (t) or description (d). */
export const featureText = (feature: Feature, part: "t" | "d") => t(`f.${feature.id}.${part}` as Key);
