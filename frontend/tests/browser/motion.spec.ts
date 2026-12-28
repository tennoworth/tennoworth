// The desktop shell's motion: what plays, what must not, and that every piece
// removes itself. Overlays live for a fraction of a second, so the page records
// each one as it is added rather than the test racing to catch it.
import { expect, test, type Page } from '@playwright/test';
import { rememberOrders } from './remembered-orders';

const OVERLAYS = ['ink-travel', 'ink-cover', 'ink-edge', 'ink-stamp', 'ink-scan', 'ink-dots', 'ink-wait'];

async function record(page: Page) {
  await page.addInitScript((names) => {
    const w = window as any;
    w.inkSeen = [];
    new MutationObserver((changes) => {
      for (const change of changes) for (const node of change.addedNodes) {
        const name = names.find((n: string) => node instanceof Element && node.classList.contains(n));
        if (name) w.inkSeen.push(name);
        if (name === 'ink-dots') w.dotsIn = (node.parentElement as HTMLElement).id;
      }
    }).observe(document, { subtree: true, childList: true });
  }, OVERLAYS);
}
const seen = (page: Page): Promise<string[]> => page.evaluate(() => (window as any).inkSeen);
const forget = (page: Page) => page.evaluate(() => { (window as any).inkSeen = []; });
const leftovers = (page: Page) => page.evaluate((names) =>
  document.querySelectorAll([...names.map((n) => `.${n}`), '[data-ink-pane]', '[data-ink-moving]', '[data-ink-to]', '[data-ink-stamped]', 'h2[aria-label]'].join()).length
  + document.getAnimations().filter((a) => a.playState === 'running' && a.timeline instanceof DocumentTimeline).length, OVERLAYS);
// A slow runner can spend a whole quarter-second animation between two frames.
const stretch = (page: Page) => page.addInitScript(() => {
  const animate = Element.prototype.animate;
  Element.prototype.animate = function (frames, options) {
    const o = options as KeyframeAnimationOptions;
    return animate.call(this, frames, { ...o, duration: Number(o.duration) * 8, delay: (o.delay ?? 0) * 8 });
  };
});
const nav = (page: Page, name: RegExp) => page.locator('.sidebar').getByRole('button', { name });

async function openSell(page: Page, query = 'sample') {
  await record(page);
  await page.goto(`/?preview-desktop&${query}`);
  await expect(page.getByRole('button', { name: 'List on WFM', exact: true })).toBeEnabled();
  await expect.poll(() => leftovers(page)).toBe(0);
  await forget(page);
}

test('a view draws in on its first visit only, and leaves nothing behind', async ({ page }) => {
  await openSell(page);
  await nav(page, /^Relics/).click();
  await expect.poll(() => seen(page)).toEqual(expect.arrayContaining(['ink-travel', 'ink-cover']));
  await expect(page.getByRole('heading', { name: 'Relics', exact: true, level: 2 })).toBeVisible();
  await expect.poll(() => leftovers(page)).toBe(0);
  await nav(page, /^Sell/).click();
  await expect.poll(() => leftovers(page)).toBe(0);
  await forget(page);
  await nav(page, /^Relics/).click();
  await expect.poll(() => leftovers(page)).toBe(0);
  expect(await seen(page)).toEqual(['ink-travel']);
});

test('rapid navigation settles on the last view with the block on it', async ({ page }) => {
  await openSell(page);
  await page.evaluate(() => {
    const items = [...document.querySelectorAll<HTMLElement>('.sidebar .nav-item')];
    for (let i = 0; i < 20; i++) items[(i * 5) % items.length].click();
    items.find((el) => el.textContent?.includes('Ledger'))!.click();
  });
  await expect.poll(() => leftovers(page)).toBe(0);
  await expect(nav(page, /^Ledger/)).toHaveAttribute('aria-current', 'page');
  await expect(page.locator('.view-pane:not([hidden])')).toHaveCount(1);
  await expect(page.getByRole('heading', { name: 'Ledger', exact: true, level: 2 })).toBeVisible();
});

test('the selection block follows the saved mark, not the pointer or the keys', async ({ page }) => {
  await openSell(page);
  const presets = page.getByRole('group', { name: 'Scope preset' });
  await presets.getByRole('button', { name: 'Default' }).focus();
  await page.keyboard.press('ArrowRight');
  await presets.getByRole('button', { name: 'Vaulted' }).hover();
  await page.waitForTimeout(100);
  expect(await seen(page)).toEqual([]);
  await presets.getByRole('button', { name: 'Trending' }).click();
  await expect.poll(() => seen(page)).toContain('ink-travel');
  await expect(presets.getByRole('button', { name: 'Trending' })).toHaveAttribute('aria-pressed', 'true');
});

async function scanFinds(page: Page, extra: number) {
  await page.evaluate(async (extra) => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    const stored = JSON.parse(await original('get_setting', { key: 'last-owned-v2' }));
    const owned = structuredClone(stored.owned);
    for (const entry of owned) { const row = Array.isArray(entry) ? entry[1] : entry; row.count = (row.count ?? 0) + extra; }
    w.__TAURI__.core.invoke = (command: string, args: any) => {
      if (command === 'scan_inventory') return Promise.resolve({ inventory: '{}', snapshot_id: 2 });
      if (command === 'evaluate_domain' && args.request.operation === 'normalize_inventory') return Promise.resolve({ operation: 'normalize_inventory', result: { owned, flat_count: owned.length, unresolved: {} } });
      return original(command, args);
    };
  }, extra);
  await page.locator('.refresh-trigger').click();
  await page.getByTestId('desktop-scan').click();
}

test('a scan that changed something sweeps once and shows the new numbers', async ({ page }) => {
  await openSell(page);
  const own = page.locator('.results td.col-owned').first();
  const before = await own.innerText();
  await scanFinds(page, 7);
  await expect.poll(() => seen(page)).toContain('ink-scan');
  await expect.poll(() => leftovers(page)).toBe(0);
  expect((await seen(page)).filter((name) => name === 'ink-scan')).toHaveLength(1);
  expect(await page.evaluate(() => (window as any).dotsIn), 'the page paints its own ground, so the dots light inside it').toBe('workspace');
  expect(Number.parseInt(await own.innerText(), 10)).toBe(Number.parseInt(before, 10) + 7);
});

test('a scan that changed nothing does not sweep', async ({ page }) => {
  await openSell(page);
  await scanFinds(page, 0);
  await expect(page.locator('.statusbar .act')).toContainText(/no changes/i);
  await page.waitForTimeout(500);
  expect(await seen(page)).not.toContain('ink-scan');
});

test('the sidebar block is still travelling after the view has opened', async ({ page }) => {
  await stretch(page);
  await openSell(page);
  const painted = await page.evaluate(async () => {
    [...document.querySelectorAll<HTMLElement>('.sidebar .nav-item')].find((el) => el.textContent?.includes('Settings'))!.click();
    const frame = () => new Promise(requestAnimationFrame);
    await frame(); await frame(); await frame();
    return document.querySelectorAll('.sidebar .ink-travel').length;
  });
  expect(painted).toBe(1);
});

test('controls under a cover take the click', async ({ page }) => {
  await stretch(page);
  await openSell(page);
  const hits = await page.evaluate(async () => {
    [...document.querySelectorAll<HTMLElement>('.sidebar .nav-item')].find((el) => el.textContent?.includes('Settings'))!.click();
    await new Promise(requestAnimationFrame); await new Promise(requestAnimationFrame);
    const covers = [...document.querySelectorAll('.ink-cover')].map((el) => el.getBoundingClientRect());
    return [...document.querySelectorAll<HTMLElement>('.view-pane:not([hidden]) :is(button, input, select)')].flatMap((el) => {
      const box = el.getBoundingClientRect();
      const x = box.left + box.width / 2, y = box.top + box.height / 2;
      if (!box.width || !covers.some((c) => x > c.left && x < c.right && y > c.top + 60 && y < c.bottom && y < innerHeight - 60)) return [];
      return [!document.elementFromPoint(x, y)?.closest('.ink-cover')];
    });
  });
  expect(hits.length).toBeGreaterThan(0);
  expect(hits).not.toContain(false);
});

test('relics recalculated behind Sell do not sweep Sell', async ({ page }) => {
  await openSell(page);
  await nav(page, /^Relics/).click();
  await nav(page, /^Sell/).click();
  await expect.poll(() => leftovers(page)).toBe(0);
  await forget(page);
  await scanFinds(page, 7);
  await expect.poll(() => seen(page)).toContain('ink-scan');
  await expect.poll(() => leftovers(page)).toBe(0);
  expect(await seen(page)).not.toContain('ink-cover');
});

test('shrinking the window settles motion at once', async ({ page }) => {
  await openSell(page);
  await nav(page, /^Ledger/).click();
  await page.setViewportSize({ width: 320, height: 640 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});

test('forced colours play none of it', async ({ page }) => {
  await page.emulateMedia({ forcedColors: 'active' });
  await openSell(page);
  await nav(page, /^Relics/).click();
  await nav(page, /^Sell/).click();
  await page.locator('.picks .pick-list').first().click();
  await expect(page.getByRole('dialog')).toBeVisible();
  expect(await seen(page)).toEqual([]);
  expect(await page.locator('.modal').evaluate((el) => getComputedStyle(el).animationName)).toBe('none');
});

test('a report picture is taken of the settled screen', async ({ page }) => {
  await openSell(page);
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.__TAURI__.core.invoke = (command: string, args: any) => {
      if (command === 'capture_report_picture') w.coversInPicture = document.querySelectorAll('.ink-cover, .ink-travel, .ink-wait').length;
      return original(command, args);
    };
    [...document.querySelectorAll<HTMLElement>('.sidebar .nav-item')].find((el) => el.textContent?.includes('Ledger'))!.click();
    [...document.querySelectorAll<HTMLElement>('button')].find((el) => el.textContent?.includes('Send feedback'))!.click();
  });
  await expect.poll(() => page.evaluate(() => (window as any).coversInPicture)).toBe(0);
});

test('sorting glides the rows to the same order it shows at rest', async ({ page }) => {
  await stretch(page);
  await openSell(page, 'sample=large');
  const names = () => page.locator('.results tbody tr').evaluateAll((rows) => rows.map((row) => (row as HTMLElement).dataset.reportName));
  await page.locator('.results').getByRole('button', { name: /^Low ask/ }).click();
  const glided = await page.locator('.results tbody tr').evaluateAll((rows) => rows.some((row) => row.getAnimations().length > 0));
  expect(glided).toBe(true);
  const order = await names();
  await expect.poll(() => leftovers(page)).toBe(0);
  expect(await names()).toEqual(order);
});

test('the receipt is stamped once the review closes, not behind it', async ({ page }) => {
  await rememberOrders(page);
  await openSell(page);
  await page.locator('.picks .pick-list').first().click();
  const dialog = page.getByRole('dialog');
  // A pick keeps its row, and so its receipt, while copies are left to sell.
  await dialog.getByRole('spinbutton', { name: /^Quantity/ }).first().fill('2');
  await dialog.getByRole('button', { name: /^Send 1 listing/ }).click();
  await expect(dialog.getByRole('button', { name: 'Done' })).toBeVisible();
  expect(await seen(page)).not.toContain('ink-stamp');
  await dialog.getByRole('button', { name: 'Done' }).click();
  await expect.poll(() => seen(page)).toContain('ink-stamp');
  await expect.poll(() => leftovers(page)).toBe(0);
  await expect(page.locator('.picks tr.receipt')).toHaveCount(1);
});

test('My orders is unknown until its first answer, then the listings are uncovered', async ({ page }) => {
  await record(page);
  await page.goto('/?preview-desktop&sample=loading');
  await nav(page, /^My orders/).click();
  const orders = page.locator('.view-pane .orders');
  await expect(orders.locator('.loading-rows')).toBeVisible();
  await expect(orders.locator('.order-filters button').first()).toHaveText(/^All\s+-/);
  await expect.poll(() => seen(page)).toContain('ink-wait');
  await expect(orders.locator('.ink-wait')).toHaveCount(1);
  await expect(orders.locator('.order-filters button').first()).toHaveText(/^All \d+$/, { timeout: 20_000 });
  await expect(orders.locator('.loading-rows')).toHaveCount(0);
  await expect(orders.locator('.ink-wait')).toHaveCount(0);
});

test('an empty or failed answer stops the wait without a sweep', async ({ page }) => {
  await record(page);
  for (const sample of ['empty', 'error']) {
    await page.goto(`/?preview-desktop&sample=${sample}`);
    await expect(page.locator('.sidebar .nav-item.active .badge')).toBeVisible();
    await page.waitForTimeout(600);
    await expect.poll(() => leftovers(page)).toBe(0);
    await forget(page);
    await nav(page, /^My orders/).click();
    const orders = page.locator('.view-pane .orders');
    await expect(orders).toContainText(sample === 'empty' ? 'No active listings' : 'Couldn\'t load orders');
    await expect(orders.locator('.loading-rows')).toHaveCount(0);
    await expect.poll(() => leftovers(page)).toBe(0);
    expect(await orders.evaluate((el) => el.closest('.view-pane')!.querySelectorAll('.ink-edge').length)).toBe(0);
    expect(await seen(page)).not.toContain('ink-edge');
    if (sample === 'error') await expect(orders.locator('.order-filters button').first()).toHaveText(/^All\s+-/);
  }
});

test('reduced motion plays none of it', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await openSell(page);
  await nav(page, /^Relics/).click();
  await nav(page, /^Ledger/).click();
  await nav(page, /^Sell/).click();
  await page.locator('.results').getByRole('button', { name: /^Low ask/ }).click();
  await scanFinds(page, 7);
  await expect(page.locator('.statusbar .act')).toContainText(/scan applied/i);
  await page.waitForTimeout(600);
  expect(await seen(page)).toEqual([]);
});

test('Gaming Mode stays still', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('html')).toHaveAttribute('data-motion', 'flow');
  await page.goto('/?preview-desktop&gaming&sample=session');
  await expect(page.locator('html')).toHaveAttribute('data-layout', 'gaming');
  await expect(page.locator('html')).not.toHaveAttribute('data-motion', 'flow');
});

test('fold-outs open and close by height, and land at their full size', async ({ page }) => {
  await stretch(page);
  await openSell(page);
  await nav(page, /^Settings/).click();
  await expect(page.locator('#settings-selling')).toBeVisible();
  await expect.poll(() => leftovers(page), { timeout: 15_000 }).toBe(0);
  const heights = (selector: string, button: string) => page.locator(selector).first().evaluate(async (box, name) => {
    const frame = () => new Promise(requestAnimationFrame);
    const at = () => Math.round(box.getBoundingClientRect().height);
    const start = at();
    box.querySelector<HTMLElement>(name)!.click();
    await frame(); await frame(); await frame();
    const moving = at();
    for (const a of box.getAnimations()) a.finish();
    return { start, moving, end: at() };
  }, button);
  for (const [box, button] of [['#settings-selling', '.rail-toggle'], ['details.troubleshooting:visible', 'summary']] as const) {
    const first = await heights(box, button);
    const back = await heights(box, button);
    for (const { start, moving, end } of [first, back]) {
      expect(Math.abs(end - start), box).toBeGreaterThan(20);
      expect(moving, box).toBeGreaterThan(Math.min(start, end));
      expect(moving, box).toBeLessThan(Math.max(start, end));
    }
    expect(back.end, box).toBe(first.start);
  }
  await page.emulateMedia({ reducedMotion: 'reduce' });
  const still = await heights('#settings-selling', '.rail-toggle');
  expect(still.moving).toBe(still.end);
});
