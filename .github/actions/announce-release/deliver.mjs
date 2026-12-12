// Posts a rendered release announcement to the project's Discord channel.
//
// Plain JavaScript with no imports beyond Node's own, because the job that
// runs it after publication holds a contents-write token and so may check out
// only `.github/actions` and install nothing (deploy-layout.test.ts). The
// runner's Node runs it there; `bun scripts/release.ts announce` imports it.
import { appendFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const API = "https://discord.com/api/v10";
const ANNOUNCEMENT_CHANNEL = 5;
const CROSSPOSTED = 1 << 0;
const SNOWFLAKE = /^\d{17,20}$/;
const TIMEOUT_MS = 15_000;

function escapeRegExp(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** Whether a channel message already announces the release at `url`. A longer
 *  version that shares the prefix (desktop-v0.10.11 in desktop-v0.10.113) does
 *  not count. */
export function carriesRelease(message, url) {
  const exact = new RegExp(`${escapeRegExp(url)}(?!\\d|\\.\\d)`);
  const texts = [
    message?.content,
    ...(message?.embeds ?? []).flatMap((embed) => [embed?.url, embed?.description]),
  ];
  return texts.some((text) => typeof text === "string" && exact.test(text));
}

export function shouldCrosspost(channelType, message) {
  return channelType === ANNOUNCEMENT_CHANNEL && ((message?.flags ?? 0) & CROSSPOSTED) === 0;
}

/**
 * Announces once: an existing message carrying the release URL among the
 * channel's latest 50 is left alone, so a re-run never posts twice, and only
 * the bot's own message is crossposted then. A failed crosspost is a warning, because the message itself is already up.
 */
export async function announce({ payload, channel, token, fetch = globalThis.fetch }) {
  const url = payload?.embeds?.[0]?.url;
  if (typeof url !== "string" || !url) throw new Error("the announcement has no release URL");
  if (!SNOWFLAKE.test(String(channel ?? ""))) throw new Error("DISCORD_RELEASE_CHANNEL is not a channel id");
  if (!token) throw new Error("DISCORD_BOT_TOKEN is not set");

  const request = async (method, path, body) => {
    let response;
    try {
      response = await fetch(`${API}${path}`, {
        method,
        headers: {
          Authorization: `Bot ${token}`,
          "Content-Type": "application/json",
          "User-Agent": "DiscordBot (https://github.com/tennoworth/tennoworth, 1)",
        },
        body: body === undefined ? undefined : JSON.stringify(body),
        signal: AbortSignal.timeout(TIMEOUT_MS),
      });
    } catch (error) {
      throw new Error(`${method} ${path}: ${error?.message ?? error}`.replaceAll(token, "[token]"));
    }
    const text = await response.text();
    if (!response.ok) {
      throw new Error(`${method} ${path}: HTTP ${response.status} ${text.slice(0, 300)}`.replaceAll(token, "[token]"));
    }
    return text ? JSON.parse(text) : null;
  };

  const warnings = [];
  const crosspost = async (channelType, message) => {
    if (!shouldCrosspost(channelType, message)) return false;
    try {
      await request("POST", `/channels/${channel}/messages/${message.id}/crosspost`);
      return true;
    } catch (error) {
      warnings.push(`crosspost failed: ${error.message}`);
      return false;
    }
  };

  const { type, last_message_id: lastMessage } = await request("GET", `/channels/${channel}`);
  const recent = await request("GET", `/channels/${channel}/messages?limit=50`);
  // Without Read Message History Discord answers with an empty list, not an
  // error, which would make every run look like the first.
  if (lastMessage && (!Array.isArray(recent) || recent.length === 0)) {
    throw new Error("the channel has messages but its history reads empty; the bot needs Read Message History");
  }
  const existing = recent.find((message) => carriesRelease(message, url));
  if (existing) {
    const { id: self } = await request("GET", "/users/@me");
    const ours = existing.author?.id === self;
    return { outcome: "present", messageId: existing.id, crossposted: ours && await crosspost(type, existing), warnings };
  }
  const posted = await request("POST", `/channels/${channel}/messages`, payload);
  return { outcome: "posted", messageId: posted?.id, crossposted: await crosspost(type, posted), warnings };
}

/** Announces and reports the outcome as workflow annotations and in the run
 *  summary. Returns the exit status. */
export async function main(env, payloadText, fetch = globalThis.fetch) {
  const summary = (line) => {
    if (env.GITHUB_STEP_SUMMARY) appendFileSync(env.GITHUB_STEP_SUMMARY, `### Discord announcement\n\n${line}\n`);
  };
  const annotation = (text) => text.replace(/\r?\n/g, " ");
  try {
    if (!payloadText) throw new Error("no announcement was rendered");
    const payload = JSON.parse(payloadText);
    const result = await announce({ payload, channel: env.DISCORD_RELEASE_CHANNEL, token: env.DISCORD_BOT_TOKEN, fetch });
    const what = result.outcome === "posted"
      ? `Posted ${payload.embeds[0].url} (message ${result.messageId})`
      : `Already announced: ${payload.embeds[0].url} (message ${result.messageId}); nothing posted`;
    const line = `${what}${result.crossposted ? ", published to following servers" : ""}.`;
    console.log(line);
    for (const warning of result.warnings) console.log(`::warning title=Discord announcement::${annotation(warning)}`);
    summary([line, ...result.warnings.map((warning) => `Warning: ${warning}`)].join("\n\n"));
    return 0;
  } catch (error) {
    const message = String(error?.message ?? error);
    const safe = env.DISCORD_BOT_TOKEN ? message.replaceAll(env.DISCORD_BOT_TOKEN, "[token]") : message;
    console.log(`::warning title=Discord announcement failed::${annotation(safe)}`);
    summary(`Not announced: ${safe}`);
    return 1;
  }
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  process.exitCode = await main(process.env, process.env.ANNOUNCEMENT);
}
