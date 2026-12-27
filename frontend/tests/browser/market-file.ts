import type { Page } from '@playwright/test';

type Item = Record<string, unknown>;
type MarketFile = { updated_at: string; items: Record<string, Item | undefined> } & Record<string, any>;

/** Changes the market file on its way to the app. Each release refreshes
 *  public/market.json, so a test pins the prices, age and items it reads. */
export const marketFile = (page: Page, change: (market: MarketFile) => void) => page.route('**/market.json', async (route) => {
  const market = await (await route.fetch()).json() as MarketFile;
  change(market);
  await route.fulfill({ json: market });
});

/** Puts an item among the first of the file: the large sample owns the first
 *  1,500, and one to seven copies of each by its place. This place gives five. */
export function ownInLargeSample(market: MarketFile, slug: string, item: Item): void {
  const rest = Object.entries(market.items).filter(([key]) => key !== slug);
  market.items = Object.fromEntries([...rest.slice(0, 4), [slug, { ...market.items[slug], ...item }], ...rest.slice(4)]);
}

/** Prices old enough for the app to say so. */
export const pricesTaken = (market: MarketFile, daysAgo: number): void => {
  market.updated_at = new Date(Date.now() - daysAgo * 86_400_000).toISOString();
};

/** Puts an item last, so the large sample owns no copy of it. */
export function missFromLargeSample(market: MarketFile, slug: string): void {
  const { [slug]: item, ...rest } = market.items;
  market.items = { ...rest, [slug]: item };
}
