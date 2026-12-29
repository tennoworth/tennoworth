import { expect, test, type Locator, type Page } from '@playwright/test';
import { marketFile, missFromLargeSample, pricesTaken } from './market-file';
import { storedSettings } from './stored-settings';

const large = '/?preview-desktop&sample=large';
const open = async (page: Page, view: string) => {
  await page.locator('.sidebar').getByRole('button', { name: new RegExp(`^${view}`) }).click();
  await expect(page.locator('main .view-header:visible')).toBeVisible();
};
/** Old prices, and the two Pyrana sets on sale that the player no longer has. */
const twoWarnings: Parameters<typeof marketFile>[1] = (market) => {
  pricesTaken(market, 5);
  missFromLargeSample(market, 'pyrana_prime_set');
};
const picks = (page: Page) => page.locator('.picks tbody tr.pick:has([data-pick])');

/** Rows whose rule above them left no trace in the picture of the page. */
async function missingRules(page: Page) {
  const picture = (await page.screenshot()).toString('base64');
  return page.evaluate(async (source) => {
    const image = new Image();
    image.src = `data:image/png;base64,${source}`;
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width = image.width; canvas.height = image.height;
    const context = canvas.getContext('2d')!;
    context.drawImage(image, 0, 0);
    const floor = document.querySelector('.key-legend')!.getBoundingClientRect().top;
    let seen = 0;
    const missing: string[] = [];
    for (const table of document.querySelectorAll('main table.tw')) {
      if (!table.checkVisibility()) continue;
      const rows = [...(table as HTMLTableElement).tBodies[0]!.rows];
      for (const row of rows.slice(1)) {
        const edge = row.getBoundingClientRect().top;
        if (edge < 60 || edge > floor - 8 || row.cells.length < 2) continue;
        seen++;
        const x = Math.round(row.cells[0]!.getBoundingClientRect().left + 4);
        const strip = context.getImageData(x, Math.round(edge) - 4, 1, 8).data;
        const light = Array.from({ length: 8 }, (_, i) => strip[i * 4]! + strip[i * 4 + 1]! + strip[i * 4 + 2]!);
        if (Math.max(...light) - Math.min(...light) < 30) missing.push(row.innerText.slice(0, 30));
      }
    }
    return { seen, missing };
  }, picture);
}

test('every table row keeps its rule wherever its edge falls', async ({ page }) => {
  // A view draws in on its first visit; the picture is of the finished page.
  await page.emulateMedia({ reducedMotion: 'reduce' });
  for (const [width, height, view] of [[1536, 864, 'Set picks'], [1360, 880, 'Relics'], [2560, 1440, 'Meta Drift']] as const) {
    await page.setViewportSize({ width, height });
    await page.goto(large);
    await expect(picks(page).first()).toBeVisible();
    await open(page, view);
    await expect(page.locator('main table.tw:visible tbody tr').nth(3)).toBeVisible();
    const { seen, missing } = await missingRules(page);
    expect(seen, view).toBeGreaterThan(2);
    expect(missing, `${view} at ${width}`).toEqual([]);
  }
});

for (const colorScheme of ['light', 'dark'] as const) {
  test(`${colorScheme} trades gauge shows its cells on the title rail`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    await page.goto(large);
    const cell = page.locator('.trade-gauge i').first();
    await expect(cell).toBeVisible();
    const ratios = await cell.evaluate((node) => {
      const paint = (value: string) => {
        const context = document.createElement('canvas').getContext('2d')!;
        context.fillStyle = value; context.fillRect(0, 0, 1, 1);
        return [...context.getImageData(0, 0, 1, 1).data].slice(0, 3);
      };
      const luminance = (value: string) => paint(value).map((v) => v / 255)
        .map((v) => (v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4))
        .reduce((sum, v, i) => sum + v * [.2126, .7152, .0722][i]!, 0);
      const ratio = (a: string, b: string) => {
        const [x, y] = [luminance(a), luminance(b)];
        return (Math.max(x, y) + .05) / (Math.min(x, y) + .05);
      };
      const rail = getComputedStyle(node.closest('.picks-head')!).backgroundColor;
      node.className = node.className.replace(/\b(plan|free|spent)\b/, 'free');
      const free = getComputedStyle(node).boxShadow.match(/rgba?\([^)]*\)/)![0];
      node.className = node.className.replace('free', 'plan');
      const plan = getComputedStyle(node).backgroundColor;
      node.className = node.className.replace('plan', 'spent');
      return { free: ratio(free, rail), plan: ratio(plan, rail), spent: ratio(getComputedStyle(node).backgroundColor, rail) };
    });
    expect(ratios.free).toBeGreaterThanOrEqual(3);
    expect(ratios.plan).toBeGreaterThanOrEqual(3);
    // A trade already used is the quiet one.
    expect(ratios.spent).toBeLessThan(ratios.plan / 1.5);
  });
}

test('focus on the current view is drawn clear of the edge of its fill', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  const current = page.locator('.sidebar [aria-current="page"]');
  await expect(current).toBeVisible();
  for (let i = 0; i < 2; i++) await page.keyboard.press('F6');
  await expect(current).toBeFocused();
  const ring = await current.evaluate((node) => {
    const { outlineOffset, outlineWidth } = getComputedStyle(node);
    return parseFloat(outlineOffset) + parseFloat(outlineWidth);
  });
  expect(ring, 'the fill shows around the ring').toBeLessThanOrEqual(-2);
});

/** How far a view is inside its list, clear of the fade; negative when cut. */
const roomInList = (item: Locator) => item.evaluate((node) => {
  const list = node.closest('nav')!;
  const [own, box] = [node.getBoundingClientRect(), list.getBoundingClientRect()];
  const fade = parseFloat(getComputedStyle(list).getPropertyValue('--scroll-fade-b')) || 0;
  return Math.min(own.top - box.top, box.bottom - fade - own.bottom);
});

for (const [width, height] of [[1280, 800], [1200, 480]] as const) {
  test(`the current view stays in sight in the sidebar at ${width}x${height}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await page.goto('/?preview-desktop&sample');
    await expect(page.locator('.sidebar [aria-current="page"]')).toBeVisible();
    for (const view of ['Settings', 'My orders', 'Sell']) {
      await page.keyboard.press('Control+k');
      await page.keyboard.type(view);
      await page.keyboard.press('Enter');
      const current = page.locator('.sidebar [aria-current="page"]');
      await expect(current).toContainText(view);
      await expect.poll(() => roomInList(current), view).toBeGreaterThanOrEqual(-0.5);
    }
  });
}

test('the current view stays in sight in the sidebar when the window shrinks', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 1000 });
  await page.goto('/?preview-desktop&sample');
  await open(page, 'Settings');
  const current = page.locator('.sidebar [aria-current="page"]');
  await expect(current).toContainText('Settings');
  await page.setViewportSize({ width: 1200, height: 480 });
  await expect.poll(() => roomInList(current)).toBeGreaterThanOrEqual(-0.5);
});

test('the view list keeps the place the player scrolled it to unless it gets shorter', async ({ page }) => {
  await page.setViewportSize({ width: 1300, height: 480 });
  await page.goto('/?preview-desktop&sample');
  await open(page, 'Settings');
  const list = page.locator('.sidebar nav');
  const top = () => list.evaluate((node) => node.scrollTop);
  await expect.poll(top).toBeGreaterThan(0);
  await list.evaluate((node) => { node.scrollTop = 0; });
  for (const [width, height] of [[1200, 480], [1200, 520]] as const) {
    await page.setViewportSize({ width, height });
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect(await top(), `${width}x${height}`).toBe(0);
  }
  await page.setViewportSize({ width: 1200, height: 480 });
  await expect.poll(top).toBeGreaterThan(0);
});

test('at 800px wide the strip of views scrolls sideways to the current one and the page stays', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 480 });
  await page.goto('/?preview-desktop&sample');
  const current = page.locator('.sidebar [aria-current="page"]');
  await expect(current).toContainText('Sell');
  for (const view of ['Settings', 'Sell']) {
    await page.keyboard.press('Control+k');
    await page.keyboard.type(view);
    await page.keyboard.press('Enter');
    await expect(current).toContainText(view);
    await expect.poll(() => current.evaluate((node) => {
      const [own, box] = [node.getBoundingClientRect(), node.closest('nav')!.getBoundingClientRect()];
      return Math.min(own.left - box.left, box.right - own.right);
    }), view).toBeGreaterThanOrEqual(-0.5);
  }
  // A change of the strip's size must not pull a page the player has scrolled.
  await page.evaluate(() => window.scrollTo({ top: 300, behavior: 'instant' }));
  await page.setViewportSize({ width: 780, height: 480 });
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  expect(await page.evaluate(() => scrollY)).toBe(300);
});

test('riven Comps that load after Try again do not pull the page back', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 480 });
  await page.goto('/?preview-desktop&sample');
  await open(page, 'Rivens');
  await page.evaluate(() => {
    const core = (window as unknown as { __TAURI__: { core: { invoke: (command: string, args: unknown) => Promise<unknown> } } }).__TAURI__.core;
    const original = core.invoke;
    let asked = 0;
    core.invoke = async (command, args) => {
      if (command !== 'riven_comps') return original(command, args);
      if (++asked === 1) throw { code: 'internal', message: 'offline' };
      await new Promise((done) => addEventListener('answer', done, { once: true }));
      return original(command, args);
    };
  });
  await page.locator('.acts').getByRole('button', { name: /^Comps / }).first().click();
  await page.getByRole('button', { name: 'Try again' }).click();
  const comps = page.getByTestId('comps-drawer');
  const workspace = page.locator('#workspace');
  await workspace.hover();
  await page.mouse.wheel(0, 5000);
  await expect(comps).not.toBeInViewport();
  // The wheel's scroll has to end before its place is read.
  let before = -1;
  await expect.poll(async () => { const last = before; before = await workspace.evaluate((node) => node.scrollTop); return before === last; }).toBe(true);
  await page.evaluate(() => dispatchEvent(new Event('answer')));
  await expect(comps).toBeFocused();
  await expect(comps.getByTestId('comps-sample')).toBeAttached();
  expect(await workspace.evaluate((node) => node.scrollTop)).toBeGreaterThanOrEqual(before);
});

for (const [lang, width] of [['en', 1200], ['de', 1360]] as const) {
  test(`Own shows the listed copies whole in ${lang} at ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 880 });
    await page.goto(`/?preview-desktop&sample&lang=${lang}`);
    await picks(page).first().locator('[data-pick]').click();
    const review = page.getByRole('dialog');
    await review.locator('tbody input[type="number"]').first().fill('1');
    await review.locator('footer button').last().click();
    const note = page.locator('td.col-owned .quantity-note.listed').first();
    await expect(note).toBeVisible();
    expect(await note.evaluate((node) => {
      const cell = node.closest('td')!;
      return cell.scrollWidth - cell.clientWidth;
    })).toBeLessThanOrEqual(0);
  });
}

// Fresh prices are what the player has most days, stale ones and a listing
// over what is owned the worst: the best pick is on screen in both.
for (const lang of ['en', 'de']) {
  test(`the smallest window shows the first pick without scrolling in ${lang}`, async ({ page }) => {
    await page.setViewportSize({ width: 1200, height: 480 });
    await marketFile(page, twoWarnings);
    await page.goto(`${large}&lang=${lang}`);
    const first = picks(page).first();
    await expect(first).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('main .ui-notice[data-tone="warn"]:visible')).toHaveCount(2);
    const [row, legend] = [await first.boundingBox(), await page.locator('.key-legend').boundingBox()];
    expect(row!.y + row!.height).toBeLessThanOrEqual(legend!.y);
  });
}

// A new player's first Sell carries the keep card, and a start that skipped a
// page says so: neither may cost the player the first pick, or its own words.
const EXTRA = [
  ['the card that nothing is kept', { 'keep-copies-nudge-dismissed': null }, '.keep-nudge'],
  ['the skipped-page notice', { view: 'meta', 'failed-start': 'meta' }, '[data-testid="skipped-page-notice"]'],
] as const;
for (const lang of ['en', 'de']) for (const [name, saved, selector] of EXTRA) {
  test(`the smallest window shows the first pick under ${name} and two notices in ${lang}`, async ({ page }) => {
    await page.setViewportSize({ width: 1200, height: 480 });
    await storedSettings(page, saved);
    await marketFile(page, twoWarnings);
    await page.goto(`${large}&lang=${lang}`);
    const first = picks(page).first();
    await expect(first).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('main .ui-notice[data-tone="warn"]:visible')).toHaveCount(2);
    const legend = (await page.locator('.key-legend').boundingBox())!.y;
    const row = (await first.boundingBox())!;
    expect(row.y + row.height).toBeLessThanOrEqual(legend);
    const extra = page.locator(selector);
    for (const part of await extra.locator('strong, .muted, .gb-body, button').all()) {
      await expect(part).toBeInViewport({ ratio: 1 });
      expect(await part.evaluate((node) => node.scrollWidth - node.clientWidth)).toBeLessThanOrEqual(1);
    }
    // What can be done from the keep strip stays: its problem and its details.
    await expect(page.locator('.keeping summary:visible')).toBeInViewport({ ratio: 1 });
    await page.locator('.keeping summary:visible').click();
    await expect(page.locator('.keeping details[open] input[type="search"]')).toBeVisible();
  });
}

for (const lang of ['en', 'de']) for (const [name, saved] of EXTRA) {
  test(`a window a little taller keeps the first pick under ${name} and two notices, and its subtitle, in ${lang}`, async ({ page }) => {
    await page.setViewportSize({ width: 1200, height: 600 });
    await storedSettings(page, saved);
    await marketFile(page, twoWarnings);
    await page.goto(`${large}&lang=${lang}`);
    const first = picks(page).first();
    await expect(first).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('main .ui-notice[data-tone="warn"]:visible')).toHaveCount(2);
    const lede = page.locator('.view-pane:not([hidden]) .view-header > .lede');
    await expect(lede).toBeHidden();
    for (const height of [660, 720]) {
      await page.setViewportSize({ width: 1200, height });
      await expect(lede).toBeVisible();
      await expect(page.locator('.picks-weekend:visible, .picks-exp:visible').first()).toBeVisible();
      const [row, legend] = [(await first.boundingBox())!, (await page.locator('.key-legend').boundingBox())!];
      expect(row.y + row.height, `${height}px tall`).toBeLessThanOrEqual(legend.y);
    }
  });
}

/** Turns the wheel over a focused number, up and then down: its value stays. */
async function steady(page: Page, field: Locator) {
  const value = await field.inputValue();
  for (const by of [-100, 100]) {
    // Each turn is a scroll of its own: the pointer leaves and comes back.
    await page.mouse.move(0, 0);
    await field.evaluate((node) => node.scrollIntoView({ block: 'center' }));
    await field.focus();
    await field.hover();
    await page.mouse.wheel(0, by);
    // Two frames, so a step would have landed.
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    await expect(field).toHaveValue(value);
  }
}

test('the wheel over a focused price, quantity or setting leaves the number alone', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 480 });
  await page.goto('/?preview-desktop&sample=session-sets');
  await expect(page.getByLabel('Trade budget')).toBeVisible();
  await steady(page, page.getByLabel('Trade budget'));
  await page.getByRole('button', { name: 'Review batch' }).click();
  const review = page.getByRole('dialog');
  const behind = await page.locator('#workspace').evaluate((node) => node.scrollTop);
  for (const name of [/^Quantity for/, /^Units per trade for/, /^Price for/]) await steady(page, review.getByLabel(name).first());
  expect(await page.locator('#workspace').evaluate((node) => node.scrollTop), 'the page behind stays').toBe(behind);

  await page.goto('/?preview-desktop&sample');
  await open(page, 'Settings');
  for (const id of ['#price-rule-offset', '#health-tolerance']) await steady(page, page.locator(id));
  await open(page, 'My orders');
  await page.getByRole('button', { name: /^Edit price/ }).first().click();
  await steady(page, page.locator('.price-input'));
});

// Turning back while the page still scrolls gives Chromium a wheel event that
// can no longer be cancelled.
test('turning the wheel back and forth over a focused number leaves it alone', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 480 });
  await page.goto('/?preview-desktop&sample=session-sets');
  const budget = page.getByLabel('Trade budget');
  await expect(budget).toBeVisible();
  await turn(page, budget);
  await page.getByRole('button', { name: 'Review batch' }).click();
  await turn(page, page.getByRole('dialog').getByLabel(/^Price for/).first());

  await page.goto('/?preview-desktop&sample');
  await open(page, 'Settings');
  await turn(page, page.locator('#price-rule-offset'));
  await open(page, 'My orders');
  await page.getByRole('button', { name: /^Edit price/ }).first().click();
  await turn(page, page.locator('.price-input'));
});

/** Turns the wheel up, down, up, down without leaving the field. */
async function turn(page: Page, field: Locator) {
  await field.scrollIntoViewIfNeeded();
  await field.focus();
  await field.hover();
  // A listener elsewhere on the page is enough for the browser to scroll
  // without waiting for the field.
  await page.evaluate(() => addEventListener('wheel', () => {}, { capture: true, passive: true }));
  const value = await field.inputValue();
  for (const by of [-100, 100, -100, 100]) {
    await page.mouse.wheel(0, by);
    await page.waitForTimeout(150);
  }
  await expect(field).toHaveValue(value);
}

test('an empty or unfinished price rule offset is refused and the saved one stays', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await open(page, 'Settings');
  const offset = page.locator('#price-rule-offset');
  const example = page.getByTestId('price-rule-example');
  const refusal = page.getByRole('alert').filter({ hasText: 'Enter a whole number from -50 to 50.' });
  const enter = async (keys: string) => {
    await offset.press('Control+a');
    await offset.press('Backspace');
    if (keys) await page.keyboard.type(keys);
    await offset.press('Tab');
  };
  await enter('-3');
  await expect(example).toContainText('17p');
  for (const keys of ['', '1e']) {
    await enter(keys);
    await expect(refusal, `"${keys}"`).toBeVisible();
    await expect(offset).toHaveValue('-3');
    await expect(example).toContainText('17p');
    // A good value clears the refusal, so the next one is seen to raise its own.
    await enter('-4');
    await expect(refusal).toHaveCount(0);
    await enter('-3');
    await expect(example).toContainText('17p');
  }
  await enter('0');
  await expect(example).toContainText('suggests 20p');
  await expect(refusal).toHaveCount(0);
});

for (const id of ['price-rule-offset', 'health-tolerance']) {
  test(`the refusal beside ${id} goes when the player types again, and a second one is new`, async ({ page }) => {
    await page.goto('/?preview-desktop&sample');
    await open(page, 'Settings');
    const field = page.locator(`#${id}`);
    const refusal = page.getByRole('alert').filter({ hasText: 'Enter a whole number from' });
    await field.fill('');
    await field.press('Tab');
    await refusal.evaluate((node) => node.setAttribute('data-first', ''));
    await field.focus();
    await page.keyboard.press('Control+a');
    await page.keyboard.type('9');
    await expect(refusal).toHaveCount(0);
    await page.keyboard.type('999');
    await page.keyboard.press('Tab');
    await expect(refusal).toHaveCount(1);
    // Only a new alert is announced; the same text left in place is not.
    await expect(refusal).not.toHaveAttribute('data-first');
  });
}
