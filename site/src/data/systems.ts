import type { ReleaseAsset } from "../hooks/useReleases";

/** The app is only for Windows. Phones that say "Windows" are long gone. */
export const onWindows = /Windows NT/i.test(navigator.userAgent);

export const isSetup = ({ name }: ReleaseAsset) => /-Setup-.*\.exe$/i.test(name);
export const isPortable = ({ name }: ReleaseAsset) => /-Portable-.*\.zip$/i.test(name);
