import { test, expect } from '@playwright/test';
import { pages, pilotItems, pilotSets, itemPath, supportPage } from '../../src/features/market/pages';
import { readFileSync } from 'node:fs';
import { decisionAnswer, decisionText, formatStampUtc, priceText, publicData } from '../../src/site/pages/model';
import { installNative } from '../../src/domain/native';

// The expected text is computed here with the same native rules the build ran.
installNative(readFileSync('src/generated/market-domain-site.wasm'));

// The built pages carry the bundled snapshot, which every desktop release
// refreshes. Expected text comes from it; model.test.ts pins the arithmetic.
function builtBo() {
  const answer = decisionAnswer(publicData(JSON.parse(readFileSync('public/market.json', 'utf8'))), 'bo_prime_set')!;
  expect(answer.outcome).not.toBe('unavailable');
  return { answer, text: decisionText(answer), day: formatStampUtc(answer.stamp) };
}

const routes = ['/', ...pages.map(p => p.path), supportPage.path, ...pilotItems.map(itemPath)];
test('built public routes expose their answers, metadata and discoverable links', async ({ request }) => {
  const sitemap = await (await request.get('/sitemap.xml')).text();
  const links = new Set<string>();
  for (const path of routes) {
    const response = await request.get(path);
    expect(response.status(), path).toBe(200);
    const html = await response.text();
    expect(html).toContain(`<link rel="canonical" href="https://tennoworth.app${path}"`);
    expect(html).toMatch(/<h1[^>]*>[^<]+/);
    if (path !== supportPage.path) expect(html).toContain('Sell Prime sets or parts?');
    for (const [,link] of html.matchAll(/<a[^>]+href="(\/[^"]*)"/g)) links.add(link.split('#')[0]);
    expect(sitemap).toContain(`<loc>https://tennoworth.app${path}</loc>`);
  }
  for (const link of links) expect((await request.get(link || '/')).status(), link).toBe(200);
  expect((await request.get('/items/unknown-pilot-item/')).status()).toBe(404);
  expect((await request.get('/assets/unknown.js')).status()).toBe(404);
});

test('a failed interactive shell leaves the prerendered homepage readable', async ({ page }) => {
  let blocked = 0;
  await page.route(/\/HostedShell-[^/]+\.js$/, route => { blocked++; return route.abort(); });
  await page.goto('/');
  await expect(page.getByRole('heading', { level: 1, name: 'TennoWorth' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Sell Prime sets or parts?' })).toBeVisible();
  // A renamed chunk would stop matching the route; fail instead of passing blind.
  expect(blocked).toBeGreaterThan(0);
});

for (const mode of ['light', 'dark'] as const) for (const size of [{ width:320, height:740 }, { width:820, height:1180 }, { width:900, height:480 }, { width:1440, height:900 }]) {
  test(`public pages retain their theme and fit ${mode} ${size.width}x${size.height}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: mode }); await page.setViewportSize(size);
    const errors: string[] = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', message => { if (message.type() === 'warning' && message.text().includes('hydration')) errors.push(`${page.url()}: ${message.text()}`); });
    for (const path of [...pages.map(page => page.path), supportPage.path, itemPath(pilotItems[0])]) {
      await page.goto(path);
      await expect(page.getByRole('heading', { level:1 })).toHaveCount(1);
      await expect(page.getByRole('radio', { name: 'System' })).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      // Tables fit their pane through the fit steps rather than scrolling sideways unseen.
      expect(await page.evaluate(() => [...document.querySelectorAll<HTMLElement>('.public-table')].filter(box => box.scrollWidth > box.clientWidth + 1).length), path).toBe(0);
      expect(await page.locator('html').getAttribute('data-mode')).toBe(mode);
      await page.screenshot({ path: `test-results/public/${test.info().project.name}-${mode}-${size.width}-${path.split('/').filter(Boolean).join('-')}.png` });
    }
    expect(errors).toEqual([]);
  });
}

// Number columns size to their content: a fixed width once cut the biggest
// movers to "▲15…" at every desktop width, which the fit cannot see.
for (const size of [{ width:320, height:740 }, { width:390, height:844 }, { width:768, height:1024 }, { width:820, height:1180 }, { width:1360, height:880 }, { width:1920, height:1080 }]) test(`landing table cells are never cut ${size.width}`, async ({ page }) => {
  await page.setViewportSize(size);
  await page.goto('/?q=prime');
  await expect(page.locator('.desk tbody tr').first()).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  await expect(page.locator('table.sample')).toBeVisible();
  const cut = await page.evaluate(() => [...document.querySelectorAll<HTMLElement>('main table.tw :is(td, th)')]
    .filter(cell => cell.getClientRects().length && cell.scrollWidth > cell.clientWidth + 1).map(cell => cell.textContent?.trim()));
  expect(cut).toEqual([]);
});

// The strip reserves the market's age while the snapshot loads, so its
// arrival does not move the page; and a phone keeps the documented rows.
for (const width of [320, 390, 768, 1360]) test(`the site strip keeps its height when the market arrives ${width}`, async ({ page }) => {
  await page.setViewportSize({ width, height: 800 });
  let release!: () => void;
  const held = new Promise<void>(done => { release = done; });
  // Baro's countdown takes a row at 320, and between his leaving and the next
  // snapshot there is none.
  await page.route('**/market.json', async route => {
    await held;
    const response = await route.fetch();
    const market = await response.json();
    market.baro = { ...market.baro, activation: new Date(Date.now() - 3_600_000).toISOString(), expiry: new Date(Date.now() + 40 * 3_600_000).toISOString() };
    await route.fulfill({ response, json: market });
  });
  await page.goto('/');
  await expect(page.locator('.landing-loading')).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  const strip = page.locator('header.statusbar');
  const loading = (await strip.boundingBox())!.height;
  release();
  await expect(page.locator('.desk tbody tr').first()).toBeVisible();
  expect((await strip.boundingBox())!.height).toBe(loading);
  if (width <= 390) {
    const rows = await strip.evaluate(header => new Set([...header.children].filter(c => c.getClientRects().length).map(c => Math.round(c.getBoundingClientRect().top))).size);
    expect(rows).toBe(width < 375 ? 3 : 2);
  }
});

// The phone menu is a popover: Escape, a click outside and focus leaving close it.
test('the phone menu closes like a popover', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  const menu = page.locator('details.site-menu');
  await expect(menu.locator('summary')).toHaveAccessibleName('Site menu');
  await menu.locator('summary').click();
  await expect(menu).toHaveJSProperty('open', true);
  await page.keyboard.press('Escape');
  await expect(menu).toHaveJSProperty('open', false);
  await expect(menu.locator('summary')).toBeFocused();
  await menu.locator('summary').click();
  await page.mouse.click(5, 700);
  await expect(menu).toHaveJSProperty('open', false);
  await menu.locator('summary').click();
  await page.keyboard.press('Tab');
  await expect(menu).toHaveJSProperty('open', true);
  for (let i = 0; i < 5; i++) await page.keyboard.press('Tab');
  await expect(menu).toHaveJSProperty('open', false);
});

// A fit measures straight after setting each step, so anything that delays
// layout (the reduced-motion rule once gave every property a 0.01ms
// transition) makes it measure the previous step and never settle.
for (const reducedMotion of ['reduce', 'no-preference'] as const) test(`fitted tables settle, reduced motion ${reducedMotion}`, async ({ page }) => {
  await page.emulateMedia({ reducedMotion }); await page.setViewportSize({ width: 375, height: 812 });
  await page.goto('/');
  await expect(page.locator('.scroll[data-fit]').first()).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  // Sampled once a frame: a fit writes every step it tries, so only a step
  // that differs between frames shows the table has not settled.
  const settled = await page.evaluate(() => new Promise<{ changes: number; overflowing: number; tables: number }>(done => {
    const boxes = [...document.querySelectorAll<HTMLElement>('.scroll[data-fit]')];
    const steps = () => boxes.map(box => box.dataset.fit).join();
    let last = steps(), changes = 0;
    const until = performance.now() + 1000;
    const sample = () => {
      const now = steps();
      if (now !== last) { changes++; last = now; }
      if (performance.now() < until) requestAnimationFrame(sample);
      else done({ changes, overflowing: boxes.filter(box => box.scrollWidth > box.clientWidth + 1).length, tables: boxes.length });
    };
    requestAnimationFrame(sample);
  }));
  expect(settled.tables).toBeGreaterThan(0);
  expect(settled).toMatchObject({ changes: 0, overflowing: 0 });
});

// Before the page runs there is no fit, so a guide table must fit a phone as built.
for (const width of [320, 390]) test(`guide tables fit a phone without JavaScript ${width}`, async ({ browser }) => {
  const context = await browser.newContext({ javaScriptEnabled: false, viewport: { width, height: 800 } });
  const page = await context.newPage();
  for (const path of ['/tools/ducats-vs-platinum/', '/what-to-sell/', '/guides/sell-prime-sets-or-parts/', itemPath('bo_prime_set')]) {
    await page.goto(`http://127.0.0.1:5189${path}`);
    expect(await page.evaluate(() => [...document.querySelectorAll<HTMLElement>('.public-table')].filter(box => box.scrollWidth > box.clientWidth + 1).length), path).toBe(0);
  }
  await context.close();
});

test('dated answers survive without JavaScript', async ({ browser }) => {
  const context = await browser.newContext({ javaScriptEnabled: false });
  const page = await context.newPage();
  for (const path of routes) {
    await page.goto(`http://127.0.0.1:5189${path}`);
    await expect(page.getByRole('heading', { level:1 })).toBeVisible();
    if (path.includes('/items/') || path === '/guides/sell-prime-sets-or-parts/' || path.includes('/tools/') || path === '/what-to-sell/') await expect(page.getByText('Snapshot ', { exact: false }).first()).toBeVisible();
  }
  await context.close();
});

test('search handles empty results and refresh failure preserves the dated comparison', async ({ page }) => {
  await page.route('**/market.json', route => route.abort());
  await page.goto('/tools/ducats-vs-platinum/');
  await expect(page.getByRole('status')).toContainText('Refresh unavailable');
  const search = page.getByRole('searchbox');
  await search.fill('no-such-prime-item');
  await expect(page.getByText('No priced parts match this search.')).toBeVisible();
  await search.fill('');
  await expect(page.locator('tbody tr')).toHaveCount(60);
  await page.getByRole('radio', { name:'Light', exact:true }).click();
  await expect(search).toHaveValue('');
});

test('new snapshots replace comparisons together; older or malformed data cannot erase them', async ({ page }) => {
  const { readFileSync } = await import('node:fs');
  const bundled = JSON.parse(readFileSync('public/market.json', 'utf8'));
  const bundledAt = Date.parse(bundled.updated_at);
  const newer = structuredClone(bundled);
  newer.updated_at = new Date(bundledAt + 60 * 60 * 1000).toISOString();
  newer.items.bo_prime_set.median_now = 999;
  await page.route('**/market.json', route => route.fulfill({ json:newer }));
  await page.goto('/items/bo_prime_set/');
  await expect(page.getByRole('status')).toContainText('Updated to the newer snapshot');
  await expect(page.getByText('999p', { exact:true }).first()).toBeVisible();
  await expect(page.locator('time')).toHaveAttribute('datetime', newer.updated_at);
  const older = structuredClone(bundled); older.updated_at = new Date(bundledAt - 60 * 60 * 1000).toISOString(); older.items.bo_prime_set.median_now = 888;
  await page.route('**/market.json', route => route.fulfill({ json:older }));
  await page.reload();
  // A check that finds nothing newer says nothing: the notice already dates the figures.
  await expect(page.getByRole('status')).toHaveText('');
  await expect(page.locator('time')).toHaveAttribute('datetime', bundled.updated_at);
  await expect(page.getByText('888p', { exact:true })).toHaveCount(0);
  await page.route('**/market.json', route => route.fulfill({ json:null }));
  await page.reload();
  await expect(page.getByRole('status')).toContainText('Refresh unavailable');
  await expect(page.locator('time')).toHaveAttribute('datetime', bundled.updated_at);
});

test('enlarged text and keyboard navigation keep the comparison reachable', async ({ page }) => {
  await page.setViewportSize({ width:640, height:480 });
  await page.goto('/guides/sell-prime-sets-or-parts/');
  await expect(page.getByRole('radio', { name:'System' })).toBeVisible();
  await page.evaluate(() => { document.documentElement.style.zoom = '2'; });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  const table = page.getByRole('region', { name:/Bo Prime price comparison/ });
  await table.focus(); await page.keyboard.press('ArrowRight');
  await expect(table).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(page.getByRole('link', { name:/Skip bo prime price comparison/ })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('note', { name:'End of bo prime price comparison' })).toBeFocused();
});

test('ducat comparisons exclude set totals in initial HTML and after a snapshot refresh', async ({ page, request }) => {
  await page.goto('/items/bo_prime_set/');
  await expect(page.locator('dt').filter({hasText:'Individual-part ducats'}).locator('+ dd')).toHaveText('Unavailable');
  const html = await (await request.get('/tools/ducats-vs-platinum/')).text();
  expect(html.match(/<tbody>([\s\S]*?)<\/tbody>/)?.[1]).not.toMatch(/Prime Set<\/a>/);
  const { readFileSync } = await import('node:fs');
  const snapshot = JSON.parse(readFileSync('public/market.json','utf8'));
  snapshot.updated_at = new Date(Date.parse(snapshot.updated_at) + 1000).toISOString();
  snapshot.items.bo_prime_set.median_now = 0.01;
  await page.route('**/market.json', route => route.fulfill({json:snapshot}));
  await page.goto('/tools/ducats-vs-platinum/');
  await expect(page.getByRole('status')).toContainText('Updated to the newer snapshot');
  await expect(page.locator('tbody')).not.toContainText('Prime Set');
  await page.getByRole('searchbox').fill('Bo Prime Ornament');
  await expect(page.locator('tbody')).toContainText('Bo Prime Ornament');
});

test('troubleshooting is a complete static answer without a market request', async ({ page }) => {
  const requests: string[] = [];
  page.on('request', request => { if (request.url().endsWith('/market.json')) requests.push(request.url()); });
  await page.goto('/guides/warframe-market-items-not-selling/');
  await expect(page.getByRole('radio', {name:'System'})).toBeVisible();
  await expect(page.getByRole('heading', {name:'2. Check that the listing is visible'})).toBeVisible();
  await expect(page.getByText('A check does not automatically reprice it.', {exact:false})).toBeVisible();
  expect(requests).toEqual([]);
});

test('the support page works without JavaScript and is reached from the site strip', async ({ browser }) => {
  const context = await browser.newContext({ javaScriptEnabled: false });
  const page = await context.newPage();
  await page.goto('/desktop/');
  await page.getByRole('navigation', { name: 'Site' }).getByRole('link', { name: 'Support' }).click();
  await expect(page).toHaveURL(/\/support\/$/);
  await expect(page.getByRole('heading', { level: 1, name: 'Support TennoWorth' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Support on Ko-fi' })).toHaveAttribute('href', 'https://ko-fi.com/prowly');
  await expect(page.getByRole('navigation', { name: 'Site' }).getByRole('link', { name: 'Support' })).toHaveAttribute('aria-current', 'page');
  await context.close();
});

test('pages that load no market claim no age for it', async ({ page }) => {
  await page.clock.setFixedTime(Date.now() + 3 * 86_400_000);
  for (const path of ['/support/', '/desktop/', '/guides/warframe-market-items-not-selling/']) {
    await page.goto(path);
    await expect(page.getByRole('radio', { name: 'System' })).toBeVisible();
    await expect(page.locator('header.statusbar .cell.market'), path).toHaveCount(0);
  }
  await page.goto('/tools/ducats-vs-platinum/');
  await expect(page.locator('header.statusbar .cell.market')).toContainText('Stale');
});

test('the phone menu leads to the support page', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 740 });
  await page.goto('/desktop/');
  await page.getByText('Menu', { exact: false }).first().click();
  await page.locator('.site-menu').getByRole('link', { name: 'Support' }).click();
  await expect(page).toHaveURL(/\/support\/$/);
});

test('the support page asks for no market data', async ({ page }) => {
  const requests: string[] = [];
  page.on('request', request => { if (request.url().endsWith('/market.json')) requests.push(request.url()); });
  await page.goto('/support/');
  await expect(page.getByRole('radio', { name: 'System' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Support on Ko-fi' })).toBeVisible();
  expect(requests).toEqual([]);
});

test('desktop demonstration reuses the themed sample and its keyboard tabs', async ({ page }) => {
  await page.goto('/desktop/');
  await expect(page.getByText('Illustrative sample data:', {exact:false})).toBeVisible();
  await page.getByRole('tab', {name:'Sell',exact:true}).focus();
  await page.keyboard.press('ArrowDown');
  await expect(page.getByRole('tab',{name:'Set picks',exact:true})).toHaveAttribute('aria-selected','true');
  await expect(page.getByRole('tabpanel')).toContainText('Saryn Prime Set');
  await page.getByRole('radio',{name:'Dark',exact:true}).click();
  await expect(page.getByRole('tab',{name:'Set picks',exact:true})).toHaveAttribute('aria-selected','true');
});

test('dated history loads only on demand, preserves gaps, pages and retries failures', async ({ page }) => {
  let loads = 0;
  await page.route('**/history.json', route => { loads++; return route.fulfill({status:503,body:'Unavailable'}); });
  await page.goto('/items/bo_prime_set/');
  await expect(page.getByRole('radio',{name:'System'})).toBeVisible();
  expect(loads).toBe(0);
  await page.getByRole('button',{name:'Load dated history'}).click();
  await expect(page.getByText('Dated history is unavailable or cannot be matched', {exact:false})).toBeVisible();
  const start = '2025-12-01'; const days = 120;
  const through = new Date(Date.parse(start+'T00:00:00Z') + (days-1)*86_400_000).toISOString().slice(0,10);
  const medians: Array<number|null> = Array(days).fill(12); medians[119] = null;
  const history = {start,days,through,generated_at:'2026-04-01T00:00:00Z',items:{bo_prime_set:{median:medians,volume:Array(days).fill(0)}},missing_days:[through]};
  await page.route('**/history.json', route => { loads++; return route.fulfill({json:history}); });
  await page.getByRole('button',{name:'Retry dated history'}).click();
  const region = page.locator('.public-table').filter({has:page.getByRole('columnheader',{name:'Date (UTC)'})});
  await expect(region.locator('tbody tr')).toHaveCount(100);
  await expect(region.locator('tbody tr').first()).toContainText(through);
  await expect(region.locator('tbody tr').first().locator('[title="No median in the source for this day"]')).toHaveText(/^-/);
  await expect(page.getByText('The dated table requires JavaScript', { exact: false })).toHaveCount(0);
  await page.getByRole('navigation',{name:'Price history pages'}).getByRole('button',{name:'Next'}).click();
  await expect(region.locator('tbody tr')).toHaveCount(20);
  await page.getByRole('radio',{name:'Dark',exact:true}).click();
  await expect(region.locator('tbody tr')).toHaveCount(20);
  for (const mode of ['Light', 'Dark']) for (const [width, height] of [[320,740], [900,480], [1440,900]]) {
    await page.setViewportSize({width,height});
    await page.getByRole('radio',{name:mode,exact:true}).click();
    await expect(region.locator('tbody tr')).toHaveCount(20);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.getByRole('heading',{name:'Dated price history',exact:true}).evaluate(element => element.scrollIntoView({block:'start'}));
    await page.screenshot({path:`test-results/public/history-${test.info().project.name}-${mode}-${width}.png`});
  }
  expect(loads).toBe(2);
});

test('desktop sample styles are present before JavaScript', async ({ browser }) => {
  const context = await browser.newContext({javaScriptEnabled:false,viewport:{width:900,height:480}});
  const page = await context.newPage();await page.goto('http://127.0.0.1:5189/desktop/');
  await expect(page.getByRole('tabpanel')).toBeVisible();
  expect(await page.locator('.rail-panel .tabs').evaluate(element => getComputedStyle(element).display)).toBe('flex');
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await context.close();
});


test('decision summaries and dated metadata are in the initial HTML for pilot sets', async ({ request }) => {
  const { readFileSync } = await import('node:fs');
  const bundled = JSON.parse(readFileSync('public/market.json', 'utf8'));
  const snapshotDay = formatStampUtc(bundled.updated_at);
  for (const slug of pilotSets) {
    const html = await (await request.get(itemPath(slug))).text();
    expect(html, slug).toContain('Set or parts?');
    expect(html, slug).toMatch(/class="decision/);
    expect(html, slug).toContain('summed parts');
    expect(html, slug).toContain('quantity-weighted sum of component medians, not a bundle median');
    expect(html, slug).toContain('Copy decision');
    expect(html, slug).toContain('Decision text');
    expect(html, slug).toMatch(/<meta property="og:title" content="[^"]+summed parts[^"]*" \/>/);
    expect(html, slug).toMatch(new RegExp(`<meta\\s+property="og:description"\\s+content="[^"]+Snapshot ${snapshotDay}[^"]*"`));
  }
  const bo = await (await request.get(itemPath('bo_prime_set'))).text();
  expect(bo).toContain(builtBo().text.headline);
  expect(bo).toContain('One set versus 4 component copies across 3 distinct items.');
  expect(bo).toContain('<title>Bo Prime Set Prices &amp; Selling Context | TennoWorth</title>');
  // A reader without JavaScript is told why the dated table never loads.
  expect(bo).toContain('The dated table requires JavaScript.');
  const part = await (await request.get(itemPath('bo_prime_blueprint'))).text();
  expect(part).not.toContain('Set or parts?');
  expect(part).not.toContain('Check part orders');
});

test('a newer snapshot refreshes the decision atomically while the built preview stays dated', async ({ page, request }) => {
  const { readFileSync } = await import('node:fs');
  const bundled = JSON.parse(readFileSync('public/market.json', 'utf8'));
  const newer = structuredClone(bundled);
  newer.updated_at = new Date(Date.parse(bundled.updated_at) + 3_600_000).toISOString();
  newer.items.bo_prime_set.median_now = 70;
  newer.items.bo_prime_set.vol = 72;
  newer.items.bo_prime_blueprint.median_now = 12;
  newer.items.bo_prime_handle.median_now = 15;
  newer.items.bo_prime_ornament.median_now = 19;
  await page.route('**/market.json', route => route.fulfill({ json: newer }));
  await page.goto(itemPath('bo_prime_set'));
  const block = page.locator('.decision');
  await expect(block).toContainText('The set is 5p above the summed parts.');
  await expect(block).toContainText('65p');
  const built = builtBo();
  await expect(block).toContainText(`Updated since this page was built (${built.day})`);
  // The refreshed block legitimately shows 70p and 65p; the built parts total is
  // only proof of a stale render when the snapshot did not land on either.
  if (![65, 70].includes(built.answer.partsTotal)) await expect(block).not.toContainText(priceText(built.answer.partsTotal));
  await expect(page.getByText('65p', { exact: true }).first()).toBeVisible();
  await expect(block.locator('pre')).toContainText('65p');
  await expect(block.locator('pre')).toContainText('not evidence of sale speed');
  const html = await (await request.get(itemPath('bo_prime_set'))).text();
  expect(html).toContain(`${priceText(built.answer.setPrice)} set vs ${priceText(built.answer.partsTotal)} summed parts (${built.day})`);
});

test('missing evidence suppresses the verdict and keeps the links', async ({ page }) => {
  const { readFileSync } = await import('node:fs');
  const newer = JSON.parse(readFileSync('public/market.json', 'utf8'));
  newer.updated_at = new Date(Date.parse(newer.updated_at) + 3_600_000).toISOString();
  delete newer.items.bo_prime_ornament.median_now;
  await page.route('**/market.json', route => route.fulfill({ json: newer }));
  await page.goto(itemPath('bo_prime_set'));
  const block = page.locator('.decision');
  await expect(block).toContainText('Not enough comparable evidence for a set-versus-parts verdict.');
  await expect(block).not.toContainText('above the set');
  await expect(block).toContainText('Unavailable');
  await expect(block.getByRole('link', { name: 'Check current set orders' })).toBeVisible();
  await expect(block.getByRole('button', { name: 'Copy decision' })).toBeEnabled();
});

test('decision answer survives without JavaScript and announces copy failure', async ({ browser }) => {
  const context = await browser.newContext({ javaScriptEnabled: false });
  const page = await context.newPage();
  await page.goto('http://127.0.0.1:5189' + itemPath('bo_prime_set'));
  // The advice is the summary's title; the fact it rests on follows.
  await expect(page.getByRole('heading', { name: builtBo().text.advice })).toBeVisible();
  await expect(page.locator('.decision-quantities')).toHaveText('One set versus 4 component copies across 3 distinct items.');
  await expect(page.getByRole('button', { name: 'Copy decision' })).toBeDisabled();
  await expect(page.getByText('Decision text')).toBeVisible();
  await expect(page.getByRole('link', { name: 'Check current set orders' })).toHaveAttribute('href', 'https://warframe.market/items/bo_prime_set');
  await context.close();
});

test('decision copy reports success', async ({ browser, browserName }) => {
  test.skip(browserName === 'webkit', 'WebKit does not expose clipboard permissions');
  const context = await browser.newContext();
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: 'http://127.0.0.1:5189' });
  const page = await context.newPage();
  await page.goto(itemPath('bo_prime_set'));
  await page.getByRole('button', { name: 'Copy decision' }).click();
  await expect(page.getByText('Decision copied.')).toBeVisible();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  const { answer } = builtBo();
  expect(copied).toContain(`Bo Prime Set: set ${priceText(answer.setPrice)} vs ${priceText(answer.partsTotal)} summed parts`);
  expect(copied).toContain('not evidence of sale speed');
  await context.close();
});

test('decision copy falls back when the Clipboard API is absent', async ({ browser }) => {
  const context = await browser.newContext();
  const page = await context.newPage();
  await page.addInitScript(() => {
    Object.defineProperty(Navigator.prototype, 'clipboard', { configurable: true, get: () => undefined });
    document.execCommand = () => true;
  });
  await page.goto(itemPath('bo_prime_set'));
  await page.getByRole('button', { name: 'Copy decision' }).click();
  await expect(page.getByText('Decision copied.')).toBeVisible();
  await context.close();
});

test('decision copy failure opens the selectable text and announces it', async ({ browser }) => {
  const context = await browser.newContext();
  const page = await context.newPage();
  await page.addInitScript(() => {
    Object.defineProperty(Navigator.prototype, 'clipboard', { configurable: true, get: () => ({ writeText: () => Promise.reject(new Error('blocked')) }) });
    document.execCommand = () => false;
  });
  await page.goto(itemPath('bo_prime_set'));
  await page.getByRole('button', { name: 'Copy decision' }).click();
  await expect(page.getByText(/Couldn.t copy/)).toBeVisible();
  await expect(page.locator('.decision-text')).toHaveJSProperty('open', true);
  await context.close();
});

test('equal or older snapshots do not replace the decision', async ({ page }) => {
  const { readFileSync } = await import('node:fs');
  const bundled = JSON.parse(readFileSync('public/market.json', 'utf8'));
  const equal = structuredClone(bundled);
  equal.items.bo_prime_set.median_now = 777;
  await page.route('**/market.json', route => route.fulfill({ json: equal }));
  await page.goto(itemPath('bo_prime_set'));
  await expect(page.locator('.decision')).not.toContainText('777p');
  await expect(page.locator('.decision')).toContainText(builtBo().text.headline);
  await expect(page.getByRole('status')).toHaveText('');
});

test('decision is before the prose and exposes component orders on set pages only', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 740 });
  await page.goto(itemPath('bo_prime_set'));
  const decision = await page.locator('.decision').boundingBox();
  const prose = await page.locator('.public-prose > p').first().boundingBox();
  expect(decision!.y).toBeLessThan(prose!.y);
  const partOrders = await page.getByRole('link', { name: 'Check part orders' }).evaluateAll(links => links.map(link => link.getAttribute('href')));
  expect(partOrders).toEqual(['https://warframe.market/items/bo_prime_blueprint', 'https://warframe.market/items/bo_prime_handle', 'https://warframe.market/items/bo_prime_ornament']);
  const action = await page.getByRole('button', { name: 'Copy decision' }).boundingBox();
  expect(action!.y).toBeLessThan(740);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.goto(itemPath('bo_prime_blueprint'));
  await expect(page.locator('.decision')).toHaveCount(0);
  await expect(page.getByRole('link', { name: 'Check part orders' })).toHaveCount(0);
});

const missing = ['/no-such-page/', '/items/not-a-real-item/', '/guides/nope'];
test('missing pages are a real 404 with the public chrome and no indexable copy', async ({ request }) => {
  const sitemap = await (await request.get('/sitemap.xml')).text();
  expect(sitemap).not.toContain('404');
  for (const path of missing) {
    const response = await request.get(path);
    expect(response.status(), path).toBe(404);
    const html = await response.text();
    expect(html).toContain('<title>Page not found | TennoWorth</title>');
    expect(html).toContain('<meta name="robots" content="noindex">');
    expect(html).not.toContain('rel="canonical"');
    expect(html).not.toMatch(/<script type=|modulepreload|public-page-data/);
    expect(html).toContain('<script src="/theme-boot.js"></script>');
    expect(html).toContain('aria-label="Selling guides"');
    for (const [,link] of html.matchAll(/<a[^>]+href="(\/[^"#]*)/g)) expect((await request.get(link)).status(), link).toBe(200);
  }
});

for (const mode of ['light', 'dark'] as const) test(`the 404 page is themed and fits ${mode}`, async ({ page }) => {
  await page.emulateMedia({ colorScheme: mode });
  for (const size of [{ width:320, height:740 }, { width:900, height:480 }, { width:1440, height:900 }]) {
    await page.setViewportSize(size);
    const response = await page.goto('/no-such-page/');
    expect(response!.status()).toBe(404);
    await expect(page.getByRole('heading', { level:1, name:'Page not found' })).toBeVisible();
    await expect(page.getByRole('navigation', { name:'Selling guides' }).getByRole('link')).toHaveCount(pages.length);
    expect(await page.locator('html').getAttribute('data-look')).toBe('yorha');
    expect(await page.locator('html').getAttribute('data-mode')).toBe(mode);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.screenshot({ path: `test-results/public/${test.info().project.name}-${mode}-${size.width}-404.png`, fullPage: true });
  }
});

test('the 404 search works without JavaScript and lands on the restored search', async ({ browser, page }) => {
  const context = await browser.newContext({ javaScriptEnabled: false });
  const noJs = await context.newPage();
  await noJs.goto('http://127.0.0.1:5189/no-such-page/');
  await noJs.getByRole('searchbox', { name:'Search the market' }).fill('bo prime');
  await noJs.getByRole('button', { name:'Search' }).click();
  await expect(noJs).toHaveURL(/\/\?q=bo\+prime$/);
  await context.close();
  await page.goto('/no-such-page/');
  await page.getByRole('searchbox', { name:'Search the market' }).fill('bo prime');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('textbox', { name:'Search items' })).toHaveValue('bo prime');
  await expect(page.getByRole('region', { name:/Search results/ }).getByRole('button', { name:'Bo Prime Set', exact:true })).toBeVisible();
});

test('Back from an item page returns to the same search', async ({ page }) => {
  await page.goto('/');
  const search = page.getByRole('textbox', { name:'Search items' });
  await search.fill('bo prime');
  await expect(page).toHaveURL(/\/\?q=bo\+prime$/);
  const results = page.getByRole('region', { name:/Search results/ });
  await results.getByRole('button', { name:'Bo Prime Set', exact:true }).click();
  await page.getByRole('link', { name:'Full price page' }).click();
  await expect(page).toHaveURL(/\/items\/bo_prime_set\/$/);
  await page.goBack();
  await expect(page).toHaveURL(/\/\?q=bo\+prime$/);
  await expect(search).toHaveValue('bo prime');
  await expect(results.getByRole('button', { name:'Bo Prime Set', exact:true })).toBeVisible();
});

test('prerendered words are never covered, and sorting the ducat table glides its rows', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).covers = 0;
    const animate = Element.prototype.animate;
    Element.prototype.animate = function (frames, options) {
      return animate.call(this, frames, { ...(options as KeyframeAnimationOptions), duration: Number((options as KeyframeAnimationOptions).duration) * 8 });
    };
    new MutationObserver((changes) => {
      for (const { addedNodes } of changes) for (const node of addedNodes) if (node instanceof Element && node.matches('.ink-cover')) (window as any).covers++;
    }).observe(document, { subtree: true, childList: true });
  });
  await page.goto('/tools/ducats-vs-platinum/');
  await expect(page.locator('html')).toHaveAttribute('data-motion', 'flow');
  const byName = page.getByRole('button', { name: 'Prime part' });
  await expect(byName).toBeEnabled();
  await byName.scrollIntoViewIfNeeded();
  const gliding = await byName.evaluate(async (button: HTMLElement) => {
    button.click();
    await new Promise(requestAnimationFrame);
    return [...document.querySelectorAll('tbody tr')].filter((row) => row.getAnimations().length > 0).length;
  });
  expect(gliding).toBeGreaterThan(0);
  expect(await page.evaluate(() => (window as any).covers)).toBe(0);
});

test('on a phone the ink crosses wrapped tabs without flooding the strip', async ({ page }) => {
  // A slow runner can spend a whole quarter-second animation between two frames.
  await page.addInitScript(() => {
    const animate = Element.prototype.animate;
    Element.prototype.animate = function (frames, options) {
      const o = options as KeyframeAnimationOptions;
      return animate.call(this, frames, { ...o, duration: Number(o.duration) * 4, delay: (o.delay ?? 0) * 4 });
    };
  });
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto('/desktop/');
  await expect(page.locator('html[data-motion]')).toHaveCount(1);
  const share = await page.evaluate(async () => {
    const strip = document.querySelector<HTMLElement>('[aria-label="Desktop app surfaces"]')!;
    const tabs = strip.querySelectorAll<HTMLElement>('[role=tab]');
    strip.scrollIntoView();
    tabs[tabs.length - 1].click();
    let most = 0;
    for (let i = 0; i < 90 && (i < 5 || strip.querySelector('.ink-travel')); i++) {
      await new Promise(requestAnimationFrame);
      const ink = strip.querySelector('.ink-travel')?.getBoundingClientRect();
      if (ink) most = Math.max(most, ink.height / strip.getBoundingClientRect().height);
    }
    return most;
  });
  expect(share).toBeGreaterThan(0);
  expect(share).toBeLessThan(0.6);
});

test('tags in the site app picture keep clear of the item names', async ({ page }) => {
  await page.goto('/desktop/');
  const tags = page.locator('.mini td .tag');
  await expect(tags.first()).toBeAttached();
  const gaps = await tags.evaluateAll((all) => all.filter((tag) => tag.getClientRects().length).map((tag) => {
    const words = document.createRange();
    words.setStart(tag.parentElement!, 0);
    words.setEndBefore(tag);
    const name = [...words.getClientRects()].at(-1)!, box = tag.getBoundingClientRect();
    return box.top > name.bottom - 4 ? 8 : box.left - name.right;
  }));
  expect(gaps.length).toBeGreaterThan(0);
  expect(Math.min(...gaps)).toBeGreaterThanOrEqual(7);
});

test('the landing loads each typeface once, from files a browser keeps', async ({ page }) => {
  const fonts: string[] = [];
  page.on('request', request => { if (request.resourceType() === 'font') fonts.push(new URL(request.url()).pathname); });
  await page.goto('/');
  await expect(page.locator('td.price').first()).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  expect(fonts.map(path => path.replace(/-[\w-]{8}\.woff2$/, '')).sort()).toEqual(['/assets/tennoworth-math-shapes', '/assets/tennoworth-mono-latin', '/assets/tennoworth-sans-latin']);
});
