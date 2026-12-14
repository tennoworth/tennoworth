// Fetches the pre-scraped market snapshot from /market.json. The snapshot is
// built on the production box's schedule and served from the same origin, so
// the browser never has to call warframe.market directly.

import type { Market, PublicMarket } from '../contracts/data';
import { DesktopCmdError } from '../contracts/errors';
import { isMarket, replacesMarket } from '../domain/market';

const MARKET_URL = '/market.json';
export const MARKET_REFRESH_INTERVAL_MS = 30 * 60 * 1000;

let cached: Market | null = null;

async function fetchMarket(response: Promise<Response>): Promise<Market> {
  let r: Response;
  try {
    r = await response;
  } catch {
    throw new DesktopCmdError('market_load_failed', "Couldn't reach the market snapshot.", 'connection_error');
  }
  if (!r.ok) {
    throw new DesktopCmdError(
      'market_load_failed',
      `Couldn't load market snapshot (HTTP ${r.status}). ` +
        `In dev, run \`tennoworth-pipeline build\` from the Rust workspace to bootstrap one.`,
      r.status === 404 ? 'not_found' : 'unclassified_error',
      r.status,
    );
  }
  // A 200 is not a snapshot: reject a body that does not satisfy isMarket.
  let body: unknown;
  try {
    body = await r.json();
  } catch {
    throw new DesktopCmdError('market_load_failed', "The market snapshot is incomplete or malformed.");
  }
  if (!isMarket(body)) throw new DesktopCmdError('market_load_failed', "The market snapshot is incomplete or malformed.");
  return body;
}

export async function loadMarket(): Promise<Market> {
  if (cached) return cached;
  cached = await fetchMarket(fetch(MARKET_URL));
  return cached;
}

const PUBLIC_MARKET_URL = '/market-public.json';
let publicCached: PublicMarket | null = null;

// The slim copies are written by the next scrape after a deploy, and a dev
// checkout has none: until one exists read the full snapshot. The Vite dev
// server answers a missing file with its index.html and a 200, not a 404.
async function fetchSlimMarket(url: string, init?: RequestInit): Promise<Market> {
  const response = await fetch(url, init);
  const page = response.ok && /text\/html/.test(response.headers?.get('content-type') ?? '');
  if (response.status === 404 || page) return fetchMarket(fetch(MARKET_URL, init));
  return fetchMarket(Promise.resolve(response));
}
const fetchPublicMarket = (init?: RequestInit): Promise<PublicMarket> => fetchSlimMarket(PUBLIC_MARKET_URL, init);

// market.json without the desktop-only fields in
// tests/fixtures/public-market/home.json, for the hosted homepage.
const HOME_MARKET_URL = '/market-home.json';
let homeCached: Market | null = null;

export async function loadHomeMarket(): Promise<Market> {
  if (homeCached) return homeCached;
  homeCached = await fetchSlimMarket(HOME_MARKET_URL);
  return homeCached;
}

/** Ask the server whether a newer homepage snapshot exists. Resolves to it
 *  only when it is valid and replaces `current` under the shared ordering
 *  rule; null means keep what is shown.
 *  Rejects on a failed request, which also keeps what is shown. */
export async function revalidateHomeMarket(current: Market): Promise<Market | null> {
  const next = await fetchSlimMarket(HOME_MARKET_URL, { cache: 'no-cache' });
  if (!replacesMarket(current.updated_at, next.updated_at, Date.now())) return null;
  homeCached = next;
  return next;
}

/** The prerendered pages' refresh: only the fields they read. */
export async function loadPublicMarket(): Promise<PublicMarket> {
  if (publicCached) return publicCached;
  publicCached = await fetchPublicMarket();
  return publicCached;
}

/** As revalidateHomeMarket, for the prerendered pages' copy. */
export async function revalidatePublicMarket(current: PublicMarket): Promise<PublicMarket | null> {
  const next = await fetchPublicMarket({ cache: 'no-cache' });
  if (!replacesMarket(current.updated_at, next.updated_at, Date.now())) return null;
  publicCached = next;
  return next;
}

/** A returning visitor gets a check at most this often; the snapshot itself
 *  is rebuilt about every three hours. */
export const HOSTED_RETURN_MIN_INTERVAL_MS = 10 * 60 * 1000;

/**
 * Keep an open site tab's snapshot current: every 30 minutes and on reconnect
 * while the tab is visible, and when the visitor returns to it if the last
 * check is ten minutes old. Returns a stop function.
 */
export function startHostedMarketRevalidation(
  revalidate: () => Promise<void>,
  runtime: Window = window,
): () => void {
  const doc = runtime.document;
  let lastCheck = Date.now();
  const loop = startMarketRefreshLoop(async () => {
    if (doc.hidden) return;
    lastCheck = Date.now();
    await revalidate();
  }, runtime);
  const onReturn = (): void => {
    if (!doc.hidden && Date.now() - lastCheck >= HOSTED_RETURN_MIN_INTERVAL_MS) loop.trigger();
  };
  doc.addEventListener('visibilitychange', onReturn);
  runtime.addEventListener('focus', onReturn);
  return () => {
    loop.stop();
    doc.removeEventListener('visibilitychange', onReturn);
    runtime.removeEventListener('focus', onReturn);
  };
}

export interface MarketRefreshLoop {
  trigger(): void;
  stop(): void;
}

/**
 * Retry a desktop market refresh on reconnect and periodically while the app
 * remains open. Concurrent triggers collapse into one queued follow-up so an
 * online event arriving during a slow failed request is not lost.
 */
export function startMarketRefreshLoop(
  refresh: () => Promise<void>,
  runtime: Window = window,
): MarketRefreshLoop {
  let stopped = false;
  let running = false;
  let runAgain = false;

  const trigger = (): void => {
    if (stopped) return;
    if (running) {
      runAgain = true;
      return;
    }
    running = true;
    void refresh()
      .catch(() => {})
      .finally(() => {
        running = false;
        if (runAgain && !stopped) {
          runAgain = false;
          trigger();
        }
      });
  };

  const onOnline = (): void => trigger();
  runtime.addEventListener('online', onOnline);
  const timer = runtime.setInterval(trigger, MARKET_REFRESH_INTERVAL_MS);

  return {
    trigger,
    stop(): void {
      if (stopped) return;
      stopped = true;
      runAgain = false;
      runtime.clearInterval(timer);
      runtime.removeEventListener('online', onOnline);
    },
  };
}
