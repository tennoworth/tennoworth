import type { Page } from '@playwright/test';

// The session sample's suggested batch follows the day's market, and the tests
// that use it need two listings in it. A refreshed snapshot priced the Ivara
// Prime Neuroptics Blueprint below the minimum listing price, the planner
// rightly left it out, and every test that sends "listings" lost its second
// row. The sample's market entries are fixed here; everything else stays the
// snapshot's. Arcane Energize sits well under its usual price, so Sell waits it
// out and the batch leaves it to the other two.
export const PINNED = {
  arcane_energize: { avg: 7.1, low_sell: 7, low5_avg: 7.4, top_buy: 5, price_basis: 'unit', vol: 379, ratio: 0.05, buys: 1, sells: 22, tags: ['legendary', 'arcane_enhancement'], median_now: 7, median_90d: 10, medians_7d: [7, 7, 7, 7, 8, 8, 7], donch_top_90d: 11, donch_bot_90d: 7 },
  ivara_prime_neuroptics_blueprint: { avg: 6.6, low_sell: 5, low5_avg: 5.2, top_buy: 0, price_basis: 'unit', vol: 74, ratio: 0, buys: 0, sells: 26, tags: ['component', 'prime', 'warframe', 'blueprint'], ducats: 15, median_now: 6, median_90d: 7, medians_7d: [7, 6, 6, 7, 7, 7, 6], donch_top_90d: 9, donch_bot_90d: 5 },
  primed_flow: { avg: 36.7, low_sell: 40, low5_avg: 40, top_buy: 35, price_basis: 'unit', vol: 172, ratio: 0.17, buys: 5, sells: 29, tags: ['mod', 'legendary', 'warframe'], median_now: 35, median_90d: 30, medians_7d: [35, 40, 38.5, 39, 40, 35, 35], donch_top_90d: 40, donch_bot_90d: 20 },
};

export async function pinSampleMarket(page: Page) {
  await page.route('**/market.json', async (route) => {
    const response = await route.fetch();
    const market = await response.json();
    Object.assign(market.items, PINNED);
    await route.fulfill({ response, json: market });
  });
}

// The session-sets sample demonstrates a set worth more than its parts beside
// one whose parts are worth more. A refreshed snapshot can move either market,
// so pin those entries: Pyrana's set beats its parts, Akbolto's parts beat its
// set, whatever the day's snapshot says.
const SESSION_SETS = {
  pyrana_prime_set: 80, pyrana_prime_barrel: 10, pyrana_prime_blueprint: 12, pyrana_prime_receiver: 8,
  akbolto_prime_set: 20, akbolto_prime_barrel: 12, akbolto_prime_blueprint: 10, akbolto_prime_receiver: 14, akbolto_prime_link: 8,
};

export async function pinSessionSetsMarket(page: Page) {
  await page.route('**/market.json', async (route) => {
    const response = await route.fetch();
    const market = await response.json();
    for (const [slug, price] of Object.entries(SESSION_SETS)) {
      const item = market.items[slug];
      if (!item) continue;
      Object.assign(item, {
        avg: price, low_sell: price, low5_avg: price, low20_avg: price, top_buy: Math.max(0, price - 1),
        median_now: price, median_90d: price, medians_7d: Array(7).fill(price), donch_top_90d: price + 2, donch_bot_90d: Math.max(1, price - 2),
      });
    }
    await route.fulfill({ response, json: market });
  });
}
