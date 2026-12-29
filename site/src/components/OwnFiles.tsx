import { useEffect, useRef, useState } from "react";
import { t } from "../i18n";

const MOST = 200_000, BYTES = 4096;
type Shown = { as: "image" | "video" | "audio" | "pdf"; url: string } | { as: "text"; text: string; cut: boolean } | { as: "nothing" };

/** Like the app does it: 16 bytes in a line, and the letters among them at the right. */
function inBytes(bytes: Uint8Array) {
  const lines = [];
  for (let at = 0; at < bytes.length; at += 16) {
    const line = [...bytes.subarray(at, at + 16)];
    lines.push(`${at.toString(16).toUpperCase().padStart(6, "0")}  ${line.map((byte) => byte.toString(16).padStart(2, "0")).join(" ").toUpperCase().padEnd(47)}  ${line.map((byte) => (byte > 32 && byte < 127 ? String.fromCharCode(byte) : "·")).join("")}`);
  }
  return lines.join("\n");
}

async function asText(file: File): Promise<Shown> {
  const bytes = new Uint8Array(await file.slice(0, MOST).arrayBuffer());
  if (!bytes.includes(0)) {
    try {
      return { as: "text", text: new TextDecoder("utf-8", { fatal: true }).decode(bytes, { stream: true }), cut: file.size > MOST };
    } catch { /* Not text, so its bytes. */ }
  }
  return { as: "text", text: inBytes(bytes.subarray(0, BYTES)), cut: file.size > BYTES };
}

/** The visitor's own files where the demo was, with the arrow keys to go through them. Nothing leaves the browser. */
export default function OwnFiles({ files, close }: { files: File[]; close: () => void }) {
  const [n, setN] = useState(0);
  const [shown, setShown] = useState<Shown>();
  const place = useRef<HTMLDivElement>(null);
  const file = files[n];
  const go = (way: number) => setN((now) => (now + way + files.length) % files.length);
  const fallBack = () => { asText(file).then(setShown, () => setShown({ as: "nothing" })); };

  useEffect(() => place.current!.focus({ preventScroll: true }), []);
  useEffect(() => {
    let current = true;
    const kind = /^(image|video|audio)\//.exec(file.type)?.[1] ?? (file.type === "application/pdf" && navigator.pdfViewerEnabled ? "pdf" : "");
    if (!kind) {
      asText(file).then((text) => current && setShown(text), () => current && setShown({ as: "nothing" }));
      return () => { current = false; };
    }
    const url = URL.createObjectURL(file);
    setShown({ as: kind as "image", url });
    return () => URL.revokeObjectURL(url);
  }, [file]);

  return (
    <div ref={place} className="own" tabIndex={-1} role="group" aria-label={t("try.about")} onKeyDown={(event) => {
      const way = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
      if (event.key === "Escape") close();
      else if (way && !(event.target as HTMLElement).matches("video, audio")) go(way);
    }}>
      <div className="own-top">
        <span aria-live="polite"><bdi>{file.name}</bdi> <small>{t("try.of", { n: n + 1, all: files.length })}</small></span>
        {files.length > 1 && <><button type="button" onClick={() => go(-1)} aria-label={t("try.before")}>←</button><button type="button" onClick={() => go(1)} aria-label={t("try.next")}>→</button></>}
        <button type="button" onClick={close}>{t("try.close")}</button>
      </div>
      {shown?.as === "image" && <img key={shown.url} src={shown.url} alt={file.name} onError={fallBack} />}
      {shown?.as === "video" && <video key={shown.url} src={shown.url} controls playsInline onError={fallBack} />}
      {shown?.as === "audio" && <audio key={shown.url} src={shown.url} controls onError={fallBack} />}
      {shown?.as === "pdf" && <iframe key={shown.url} src={shown.url} title={file.name} />}
      {shown?.as === "text" && <pre tabIndex={0}>{shown.text}{shown.cut && <em>{"\n\n"}{t("try.cut")}</em>}</pre>}
      {shown?.as === "nothing" && <p>{t("try.nothing")}</p>}
    </div>
  );
}
