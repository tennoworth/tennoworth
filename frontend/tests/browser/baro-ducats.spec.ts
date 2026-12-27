import { expect, test, type Page } from '@playwright/test';
import { marketFile, missFromLargeSample, ownInLargeSample } from './market-file';

const total = async (page: Page) => {
  const line = page.locator('.baro-detail');
  await expect(line).toContainText('free to scrap');
  const [, ducats, copies] = (await line.innerText()).replace(/,/g, '').match(/(\d+)d free to scrap across (\d+)/)!;
  return { ducats: Number(ducats), copies: Number(copies) };
};
// What the preset's rows say may be sold, by the Sell table's own cells.
const presetCopies = async (page: Page) => {
  const cells = page.locator('td.col-owned');
  await expect(cells.first()).toBeVisible();
  return (await cells.allInnerTexts()).map((text) => Number(text.match(/sell (\d+)/)?.[1])).reduce((sum, n) => sum + n, 0);
};
async function keep(page: Page, copies: number) {
  await page.locator('main').getByRole('button', { name: 'Change what I keep' }).first().click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Copies of every item').fill(String(copies));
  await dialog.getByRole('button', { name: 'Save keep rules', exact: true }).click();
  await expect(dialog).toBeHidden();
}
const nav = (page: Page, name: RegExp) => page.locator('.sidebar').getByRole('button', { name }).click();

// A set that beats its parts takes their copies in the other presets; Baro
// takes parts, so his total and the preset both count them.
test('Baro and the Ducats preset count the same free copies', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=session-sets');
  await nav(page, /^Baro/);
  expect((await total(page)).copies).toBe(16);
  await page.getByRole('button', { name: /^Open Ducats preset/ }).click();
  expect(await presetCopies(page)).toBe(16);

  await nav(page, /^Baro/);
  await keep(page, 1);
  await expect(page.locator('.baro-detail')).toContainText('across 9 ducat-earning items');
  await page.getByRole('button', { name: /^Open Ducats preset/ }).click();
  await expect.poll(() => presetCopies(page)).toBe(9);
});

test('rules that hold every copy are named, with the way to change them', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=session-sets');
  await nav(page, /^Baro/);
  await keep(page, 9);
  await expect(page.locator('.baro-detail')).toContainText('held by your keep rules or already listed');
  await expect(page.getByRole('button', { name: /^Open Ducats preset/ })).toHaveCount(0);
  await nav(page, /^Sell/);
  await page.getByRole('button', { name: 'Ducats', exact: true }).click();
  await expect(page.getByText('Nothing free to scrap: 7 ducat items are held back.')).toBeVisible();
  await page.locator('.card.empty').getByRole('button', { name: 'Change what I keep' }).click();
  await expect(page.getByRole('dialog').getByLabel('Copies of every item')).toHaveValue('9');
});

// Akbolto as a set worth more than its parts: the parts still count for Baro,
// but only the fifth Barrel, beyond the two sets, is offered. The rest wait for
// the player to list one by hand.
test('only the copies beyond a set that sells better whole are offered', async ({ page }) => {
  await page.route('**/market.json', async (route) => {
    const market = await (await route.fetch()).json();
    Object.assign(market.items.akbolto_prime_set, { avg: 120, low_sell: 120, low5_avg: 120, vol: 40 });
    await route.fulfill({ json: market });
  });
  await page.goto('/?preview-desktop&sample=session-sets');
  await nav(page, /^Baro/);
  await expect(page.locator('.baro-detail')).toContainText('of them are parts of sets that sell better whole');
  await page.getByRole('button', { name: /^Open Ducats preset/ }).click();
  await expect(page.getByText('2 belong to a set that sells better whole').first()).toBeVisible();
  await expect(page.locator('.pick-actions')).toHaveCount(1);
  await page.locator('.pick-actions').getByRole('button', { name: 'List Akbolto Prime Barrel on WFM' }).click();
  const dialog = page.getByRole('dialog');
  const quantity = dialog.getByRole('spinbutton', { name: /quantity/i });
  await expect(quantity).toHaveValue('1');
  await expect(dialog).toContainText('4 copies belong to a set that sells better whole. Listing them breaks the set.');
  await quantity.fill('3');
  await expect(dialog).toContainText('This quantity takes 2 copies from a set that sells better whole.');
  await page.keyboard.press('Escape');
  await dialog.getByRole('button', { name: 'Discard' }).click();
  await expect(dialog).toBeHidden();
  await page.getByRole('button', { name: 'List Akbolto Prime Link on WFM' }).click();
  await expect(quantity).toHaveValue('2');
  await expect(dialog).toContainText('This quantity takes 2 copies from a set that sells better whole.');
  await expect(page.getByRole('dialog').getByRole('row')).toHaveCount(2);
});

// The set count is all that keeps a set's parts off the picks here, so
// without it nothing is offered, and Retry counts again.
test('a failed set count offers no parts and says so, in both layouts', async ({ page }) => {
  await page.addInitScript(() => {
    const w = globalThis as unknown as Record<string, unknown> & { __refuseSets: boolean };
    w.__refuseSets = true;
    type Invoke = (cmd: string, args?: { request?: { operation?: string } }) => Promise<unknown>;
    const refusing = (invoke: Invoke): Invoke => (cmd, args) => w.__refuseSets && args?.request?.operation === 'complete_sets' ? Promise.reject('set count offline') : invoke(cmd, args);
    for (const key of ['__TAURI_INTERNALS__', '__TAURI__']) {
      let value: { invoke?: Invoke; core?: { invoke: Invoke } } | undefined;
      Object.defineProperty(w, key, {
        configurable: true,
        get: () => value,
        set: (next: typeof value) => {
          value = next && { ...next, ...(next.invoke ? { invoke: refusing(next.invoke) } : {}), ...(next.core ? { core: { ...next.core, invoke: refusing(next.core.invoke) } } : {}) };
        },
      });
    }
  });
  await page.goto('/?preview-desktop&gaming&sample=session-sets');
  await page.getByRole('tab', { name: 'Setup' }).click();
  await page.getByRole('button', { name: /Use desktop layout/ }).click();
  await nav(page, /^Sell/);
  await page.getByRole('button', { name: 'Ducats', exact: true }).click();
  await expect(page.getByRole('alert').filter({ hasText: 'set count offline' })).toBeVisible();
  await expect(page.locator('.pick-actions')).toHaveCount(0);
  await expect(page.getByTestId('desktop-list')).toHaveAttribute('aria-disabled', 'true');
  await nav(page, /^Settings/);
  await page.getByRole('button', { name: 'Use controller layout' }).click();
  await page.getByRole('tab', { name: 'Sell now' }).click();
  const pane = page.locator('.gm-pane:not([hidden])');
  await expect(pane.getByRole('alert')).toContainText('set count offline');
  await expect(pane.getByText('Akbolto Prime')).toHaveCount(0);
  await page.evaluate(() => { (globalThis as unknown as { __refuseSets: boolean }).__refuseSets = false; });
  await pane.getByRole('button', { name: /Retry/ }).click();
  await expect(pane.getByRole('alert')).toHaveCount(0);
});

test('the pad layout opens the same review, with the line about the set', async ({ page }) => {
  await page.route('**/market.json', async (route) => {
    const market = await (await route.fetch()).json();
    Object.assign(market.items.akbolto_prime_set, { avg: 120, low_sell: 120, low5_avg: 120, vol: 40 });
    await route.fulfill({ json: market });
  });
  await page.goto('/?preview-desktop&gaming&sample=session-sets');
  await page.getByRole('tab', { name: 'Setup' }).click();
  await page.getByRole('button', { name: /Use desktop layout/ }).click();
  await nav(page, /^Sell/);
  await page.getByRole('button', { name: 'Ducats', exact: true }).click();
  await nav(page, /^Settings/);
  await page.getByRole('button', { name: 'Use controller layout' }).click();
  await page.getByRole('tab', { name: 'Sell now' }).click();
  await page.getByRole('button', { name: /Akbolto Prime Barrel/ }).click();
  await expect(page.getByRole('dialog')).toContainText('4 copies belong to a set that sells better whole. Listing them breaks the set.');
});

test('the button to the preset says when it changes Min owned', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=session-sets');
  await nav(page, /^Baro/);
  await expect(page.getByText('Also sets Min owned back to 1.')).toHaveCount(0);
  await nav(page, /^Sell/);
  await page.locator('.filter-disclosure summary').click();
  await page.getByLabel('Min owned').fill('3');
  await nav(page, /^Baro/);
  await expect(page.getByText('Also sets Min owned back to 1.')).toBeVisible();
  await page.getByRole('button', { name: /^Open Ducats preset/ }).click();
  expect(await presetCopies(page)).toBe(16);
});

// Baro brings a relic on most visits. Matched to its market item, it is an
// item like any other on every page that shows his stock.
const relicVisit = (page: Page, relic: Record<string, unknown>) => marketFile(page, (market) => {
  const visit = { activation: new Date(Date.now() - 3_600_000).toISOString(), expiry: new Date(Date.now() + 40 * 3_600_000).toISOString() };
  ownInLargeSample(market, 'neo_o1_relic', { avg: 9, low_sell: 9, median_now: 9, median_90d: 9, vol: 40 });
  market.items.primed_flow = { ...market.items.primed_flow, avg: 80, low_sell: 80, median_now: 80, median_90d: 90, vol: 200 };
  missFromLargeSample(market, 'primed_flow');
  market.baro = { ...visit, location: 'Saturn Relay', inventory_for: visit.activation, inventory: [
    { item: 'Primed Flow', slug: 'primed_flow', ducats: 350, credits: 110_000 },
    { ducats: 50, credits: 45_000, unique: '/Lotus/StoreItems/Types/Game/Projections/T3VoidProjectionVoltOdonataPrimeBronze', ...relic },
  ] };
});
const MATCHED = { item: 'Neo O1 Relic', slug: 'neo_o1_relic' };

test('a relic Baro brings has its name, price and place in what is held', async ({ page }) => {
  await relicVisit(page, MATCHED);
  await page.goto('/?preview-desktop&sample=large');
  await nav(page, /^Baro/);
  const row = page.locator('.board').getByRole('row', { name: /Neo O1 Relic/ });
  await expect(row).toContainText('9p');
  await expect(row).toContainText('18.0p');
  await nav(page, /^Calendar/);
  const visit = page.getByRole('button', { name: /Baro Ki’Teer at Saturn Relay/ }).first();
  await expect(visit).toContainText('You hold 1 affected item');
  await visit.click();
  await expect(page.getByText('You hold 1 affected item.')).toBeVisible();
  await expect(page.getByText(/could not identify/)).toHaveCount(0);
});

test('a snapshot from before relics were matched still says what it leaves out', async ({ page }) => {
  await relicVisit(page, { item: 'T3 Void Projection Volt Odonata Prime Bronze' });
  await page.goto('/?preview-desktop&sample=large');
  await nav(page, /^Calendar/);
  await page.getByRole('button', { name: /Baro Ki’Teer at Saturn Relay/ }).first().click();
  await expect(page.getByText('Nothing you hold is affected, apart from a relic we could not identify.')).toBeVisible();
});

test('the site prices the relic and promises no recovery', async ({ page }) => {
  await relicVisit(page, MATCHED);
  await page.goto('/');
  const card = page.locator('.wrap.baro');
  const row = card.getByRole('row', { name: /Neo O1 Relic/ });
  await expect(row).toContainText('9p');
  await expect(row.getByRole('link', { name: 'Neo O1 Relic' })).toHaveAttribute('href', /\/items\/neo_o1_relic$/);
  await expect(card).toContainText('His mods drop ~50% on arrival day.');
  await expect(card).not.toContainText(/recover/);
});
