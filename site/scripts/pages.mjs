// Gives every page its own address, like /downloads/, with its own title and description, so that links and search
// results open there. Also writes the text of the page into it, because search engines and AI assistants often do not
// run the script that draws the page, and 404.html, llms.txt and sitemap.xml.
import { mkdir, readdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { base, site } from "./base.mjs";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const docsDir = path.resolve(scriptDir, "../dist");
const en = JSON.parse(await readFile(path.resolve(scriptDir, "../src/i18n/en.json"), "utf8"));

const repo = "https://github.com/jasperdevs/odd-viewer";
const newest = `${repo}/releases/latest/download/App-OddViewer-`;
const escape = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** What the home page says, in the order it says it. */
function contents(s) {
  const pairs = (keys, first, second) => keys.map((key) => [s[key + first], s[key + second]]);
  const keysOf = (start, end) => Object.keys(en).filter((key) => key.startsWith(start) && key.endsWith(end)).map((key) => key.slice(0, -end.length));
  return {
    features: pairs(keysOf("f.", ".t"), ".t", ".d"),
    facts: pairs(keysOf("fact.", ".t"), ".t", ".d"),
    questions: pairs(keysOf("q.", ".q"), ".q", ".a"),
  };
}

const plain = (text) => text.replace(/[[\]]/g, "");
const times = (s) => speed.map((time, i) => [s[`speed.${i + 1}`], time]);

function asHtml(s) {
  const { features, facts, questions } = contents(s);
  const list = (items) => `<dl>${items.map(([a, b]) => `<dt>${escape(a)}</dt><dd>${escape(b)}</dd>`).join("")}</dl>`;
  return `<h1>OddViewer: ${escape(s["home.tagline"])}</h1><p>${escape(s["home.desc"])}</p>`
    + `<p>${released ? `<a href="${base}downloads/">${escape(s["home.download"])}</a>` : escape(s["home.soon"])} <a href="${repo}">GitHub</a></p>`
    + `<h2>${escape(s["home.everything"])}</h2>${list(features)}<h2>${escape(s["home.good"])}</h2>${list(facts)}`
    + `<h3>${escape(s["speed.t"])}</h3>${list(times(s))}<p>${escape(s["speed.how"])}</p>`
    + `<h2>${escape(s["terminal.t"])}</h2><p>${escape(s["terminal.d"])}</p>${list(commands.map((line, i) => [s[`terminal.${i + 1}`], `oddviewer ${line}`]))}`
    + `<h2>${escape(s["about.t"])}</h2><p>${escape(s["about.1"])}</p>`
    + `<h2>${escape(s["home.questions"])}</h2>${list(questions.map(([q, a]) => [q, plain(a)]))}`;
}

const speed = JSON.parse(await readFile(path.resolve(scriptDir, "../src/data/speed.json"), "utf8"));
const commands = JSON.parse(await readFile(path.resolve(scriptDir, "../src/data/commands.json"), "utf8"));
const releases = JSON.parse(await readFile(path.resolve(scriptDir, "../src/data/releases.json"), "utf8"));
const released = releases.length > 0;

/** Every page: its address, and what it says in a language. */
const paragraphs = (texts) => texts.map((text) => `<p>${escape(plain(text))}</p>`).join("");
const pages = [
  { path: "", title: (s) => s["meta.title"], about: (s) => s["meta.desc"], text: asHtml },
  {
    path: "downloads/", title: (s) => `${s["nav.downloads"]} - OddViewer`, about: (s) => `${s["dl.intro"]} ${s["meta.desc"]}`,
    text: (s) => `<h1>${escape(s["nav.downloads"])}</h1>${paragraphs([...(released ? [] : [s["dl.soon"], s["dl.soon.d"]]), s["dl.windows"], ...(released ? [s["dl.warn"], s["dl.zip"]] : [])])}`
      + (released ? `<ul>${releases[0].assets.map(({ name, browser_download_url }) => `<li><a href="${browser_download_url}">${name}</a></li>`).join("")}</ul>` : ""),
  },
  {
    path: "donate/", title: (s) => `${s["nav.donate"]} - OddViewer`, about: (s) => s["dn.intro"],
    text: (s) => `<h1>${escape(s["nav.donate"])}</h1>${paragraphs([s["dn.intro"], s["dn.kofi.d"], s["dn.paypal.d"], s["dn.star.d"]])}`,
  },
  {
    path: "privacy/", title: (s) => `${s["foot.privacy"]} - OddViewer`, about: (s) => s["pv.intro"],
    text: (s) => `<h1>${escape(s["foot.privacy"])}</h1>${paragraphs([s["pv.intro"]])}`
      + Object.keys(en).filter((key) => /^pv\.\w+\./.test(key)).map((key) => key.endsWith(".t") ? `<h2>${escape(s[key])}</h2>` : paragraphs([s[key]])).join(""),
  },
];

/** What the app is, in a form that search engines read. */
function structured() {
  const { features, questions } = contents(en);
  return {
    "@context": "https://schema.org",
    "@graph": [
      { "@type": "WebSite", "@id": `${site}#website`, name: "OddViewer", url: site, inLanguage: "en" },
      {
        "@type": "SoftwareApplication", "@id": `${site}#app`, name: "OddViewer", url: site, inLanguage: "en", description: en["meta.desc"],
        applicationCategory: "UtilitiesApplication", operatingSystem: "Windows 10, Windows 11", processorRequirements: "x64",
        ...(released && { softwareVersion: releases[0].tag_name.replace(/^v/, ""), datePublished: releases[0].published_at.slice(0, 10), releaseNotes: releases[0].html_url }),
        downloadUrl: `${site}downloads/`, license: "https://www.gnu.org/licenses/gpl-3.0.html",
        isAccessibleForFree: true, offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
        image: `${site}assets/site/icon-512.png`, screenshot: ["photos", "video", "pdf"].map((name) => `${site}assets/site/${name}-still.webp`),
        featureList: features.map(([name]) => name), sameAs: [repo], author: { "@type": "Person", name: "jasperdevs", url: "https://github.com/jasperdevs" },
      },
      { "@type": "FAQPage", "@id": `${site}#questions`, inLanguage: "en", mainEntity: questions.map(([name, text]) => ({ "@type": "Question", name, acceptedAnswer: { "@type": "Answer", text: plain(text) } })) },
    ],
  };
}

const indexPath = path.join(docsDir, "index.html");
const html = (await readFile(indexPath, "utf8")).replace(/\r\n/g, "\n");
const swap = (text, from, to) => {
  if (!text.includes(from)) throw new Error(`The page has no ${from}`);
  return text.replaceAll(from, () => to);
};
const root = '<div id="root"></div>';
const canonical = `<link rel="canonical" href="${site}" />`;
const openGraphUrl = `<meta property="og:url" content="${site}" />`;
const attribute = (text) => escape(text).replace(/"/g, "&quot;");

// The files of the fonts are asked for right away, not after the styles have been read.
const built = await readdir(path.join(docsDir, "assets"));
const early = [/^onest-latin-wght-normal-.*\.woff2$/, /^Oddface-Regular-.*\.woff2$/].map((font) => {
  const file = built.find((name) => font.test(name));
  if (!file) throw new Error(`The site has no ${font}`);
  return `<link rel="preload" href="${base}assets/${file}" as="font" type="font/woff2" crossorigin />`;
}).join("\n    ");

function write({ path: page, title, about, text }) {
  let out = swap(html, canonical, `<link rel="canonical" href="${site}${page}" />\n    ${early}`);
  out = swap(out, openGraphUrl, `<meta property="og:url" content="${site}${page}" />`);
  out = swap(out, en["meta.title"], attribute(title(en)));
  out = swap(out, en["meta.desc"], attribute(about(en)));
  if (!page) out = swap(out, "</head>", `  <script type="application/ld+json">${JSON.stringify(structured()).replace(/</g, "\\u003c")}</script>\n  </head>`);
  return swap(out, root, `${root}\n    <noscript>${text(en)}</noscript>`);
}

const save = async (folder, text) => {
  await mkdir(path.join(docsDir, folder), { recursive: true });
  await writeFile(path.join(docsDir, folder, "index.html"), text);
};
for (const page of pages) await save(page.path, write(page));

// An address that does not exist: the site itself says so, and search engines leave it out.
const lost = swap(swap(html, canonical, '<meta name="robots" content="noindex" />'), en["meta.title"], "404 - OddViewer");
await writeFile(path.join(docsDir, "404.html"), swap(lost, root, `${root}\n    <noscript><p>${escape(en["nf.text"])} <a href="${base}">${escape(en["nf.back"])}</a></p></noscript>`));

const { features, facts, questions } = contents(en);
const items = (list) => list.map(([a, b]) => `- **${a}**: ${b}`).join("\n");
await writeFile(path.join(docsDir, "llms.txt"), `# OddViewer

> OddViewer is a free, open-source viewer for Windows 10 and 11. ${en["home.desc"]}${released ? "" : " There is no download yet."}

- [Website](${site})
- [Downloads and what changed](${site}downloads/)
${released ? `- Newest version: [Installer](${newest}Setup-x64.exe), [Portable ZIP](${newest}Portable-x64.zip)\n` : ""}- [Privacy](${site}privacy/)
- [Every file type, key, and setting](${repo}/blob/main/docs/FEATURES.md)
- [All commands](${repo}/blob/main/docs/COMMANDS.md)
- [Source code, GPL-3.0](${repo})
- From the same maker: [OddSuite](https://jasperdevs.github.io/odd-suite/), the other apps of the family

## Features

${items(features)}

## Good to know

${items(facts)}

## ${en["speed.t"]}

${items(times(en))}

${en["speed.how"]}

## Questions

${questions.map(([q, a]) => `### ${q}\n\n${plain(a)}`).join("\n\n")}
`);
await writeFile(path.join(docsDir, "sitemap.xml"), `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${pages.map((page) => `  <url><loc>${site}${page.path}</loc></url>`).join("\n")}
</urlset>
`);
await writeFile(path.join(docsDir, "robots.txt"), `User-agent: *\nAllow: /\n\nSitemap: ${site}sitemap.xml\n`);
