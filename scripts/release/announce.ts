import { validateReleaseNotes } from "./notes";

export const RELEASE_PAGE = "https://github.com/tennoworth/tennoworth/releases/tag/desktop-v";
const MAX_TITLE = 256;
const MAX_DESCRIPTION = 4096;
const MAX_EMBED_TOTAL = 6000;
const NEUTRAL_GREY = 0x99aab5;

interface Category { name: string; bullets: { text: string; lead: string }[] }

export interface Announcement {
  embeds: [{ title: string; url: string; description: string; color: number }];
  allowed_mentions: { parse: never[] };
}

/**
 * One Discord message for a release, from its validated CHANGELOG body: the
 * title with its emoji, the introduction, the categorized changes and where to
 * download. When the whole entry is over Discord's embed limits the changes
 * shrink to their bold lead-ins, and only then is the text cut, ending with a
 * link to the full notes on the release page.
 */
export function announcementPayload(body: string, version: string): Announcement {
  validateReleaseNotes(body, version);
  const lines = body
    .replace(/\r\n/g, "\n")
    .replace(/ <!-- app-note \{[^\n]+\} -->$/gm, "")
    .split("\n");
  const first = lines.findIndex((line) => line.trim().length > 0);
  const title = lines[first].replace(/^# /, "");
  const changelogAt = lines.findIndex((line) => line.startsWith("## Changelog"));
  const updatingAt = lines.findIndex((line) => line.trim() === "## Updating");
  const intro = lines.slice(first + 1, changelogAt).join("\n").trim().split(/\n\s*\n/)
    .map((paragraph) => paragraph.trim().replace(/\s*\n\s*/g, " "))
    .join("\n\n");

  const categories: Category[] = [];
  for (const line of lines.slice(changelogAt + 1, updatingAt)) {
    if (line.startsWith("### ")) {
      categories.push({ name: line.slice(4).trim(), bullets: [] });
    } else if (/^- \S/.test(line)) {
      categories.at(-1)?.bullets.push({ text: line.slice(2).trim(), lead: "" });
    } else if (line.trim() && /^\s/.test(line)) {
      const bullet = categories.at(-1)?.bullets.at(-1);
      if (bullet) bullet.text += ` ${line.trim()}`;
    }
  }
  for (const bullet of categories.flatMap((category) => category.bullets)) {
    bullet.lead = bullet.text.match(/^\*\*.+?\*\*/)?.[0] ?? bullet.text;
  }

  const url = `${RELEASE_PAGE}${version}`;
  const updating = `TennoWorth updates itself; downloads: ${url}`;
  const changes = (key: "text" | "lead") => categories
    .map((category) => [`**${category.name}**`, ...category.bullets.map((bullet) => `- ${bullet[key]}`)].join("\n"))
    .join("\n\n");
  const room = Math.min(MAX_DESCRIPTION, MAX_EMBED_TOTAL - title.length);
  if (title.length > MAX_TITLE) throw new Error(`the release title is over Discord's ${MAX_TITLE} characters`);

  let description = [intro, changes("text"), updating].join("\n\n");
  if (description.length > room) description = [intro, changes("lead"), updating].join("\n\n");
  if (description.length > room) {
    const tail = `\n…\n\nFull notes: ${url}\n\n${updating}`;
    const kept = [intro, changes("lead")].join("\n\n").slice(0, room - tail.length);
    const cut = kept.lastIndexOf("\n");
    description = (cut > 0 ? kept.slice(0, cut) : kept) + tail;
  }

  return {
    embeds: [{ title, url, description, color: NEUTRAL_GREY }],
    allowed_mentions: { parse: [] },
  };
}
