import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';

// The calendar reads the committed snapshot's own dates; pinning the clock to
// when it was taken keeps its events in the future however old the file is.
const market = JSON.parse(readFileSync(new URL('../../public/market.json', import.meta.url), 'utf8'));
const taken = new Date(market.updated_at);

for (const scheme of ['light', 'dark'] as const) {
  for (const width of [320, 1440]) {
    test(`${scheme} hosted calendar offers three views without page overflow at ${width}px`, async ({ page }) => {
      await page.clock.install({ time: taken });
      await page.emulateMedia({ colorScheme: scheme });
      await page.setViewportSize({ width, height: 800 });
      await page.goto('/#calendar');
      const calendar = page.locator('#calendar');
      await expect(calendar.getByRole('heading', { name: 'Calendar' })).toBeVisible();
      for (const view of ['Board', 'Month', 'Lanes']) {
        await calendar.getByRole('button', { name: view, exact: true }).click();
        await expect(calendar.getByRole('button', { name: view, exact: true })).toHaveAttribute('aria-pressed', 'true');
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      }
      // Lanes is wider than a phone; it scrolls inside its own panel instead of the page.
      if (width < 1440) expect(await calendar.locator('.scroll').evaluate(el => el.scrollWidth > el.clientWidth)).toBe(true);
    });
  }
}

test('month days are chosen from the keyboard and keep focus', async ({ page }) => {
  await page.clock.install({ time: taken });
  await page.goto('/#calendar');
  const calendar = page.locator('#calendar');
  await calendar.getByRole('button', { name: 'Month', exact: true }).click();
  const days = calendar.getByRole('button', { name: /^(Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday) \d+ \w+, / });
  const target = days.nth(20);
  const label = (await target.getAttribute('aria-label'))!.split(',')[0];
  await target.focus();
  await page.keyboard.press('Enter');
  await expect(target).toBeFocused();
  await expect(target).toHaveAttribute('aria-pressed', 'true');
  await expect(calendar.getByRole('region', { name: 'Selected day' })).toContainText(label.replace(/^\w+ /, ''));
});

test('the hosted calendar remembers its view across a reload', async ({ page }) => {
  await page.clock.install({ time: taken });
  await page.goto('/#calendar');
  await page.locator('#calendar').getByRole('button', { name: 'Lanes', exact: true }).click();
  await page.reload();
  await expect(page.locator('#calendar').getByRole('button', { name: 'Lanes', exact: true })).toHaveAttribute('aria-pressed', 'true');
});

test('the desktop preview lists the calendar beside Routines', async ({ page }) => {
  await page.clock.install({ time: taken });
  await page.goto('/?preview-desktop&sample');
  await page.getByRole('button', { name: 'Calendar', exact: true }).click();
  await expect(page.getByRole('region', { name: 'Calendar' }).getByRole('region', { name: 'Next up' })).toBeVisible();
});

test('What is coming is listed only in Calendar, and Baro and Routines link to it', async ({ page }) => {
  await page.clock.install({ time: taken });
  await page.goto('/?preview-desktop&sample');
  const nav = (name: RegExp) => page.locator('.sidebar').getByRole('button', { name });
  for (const view of [/^Baro/, /^Routines/]) {
    await nav(view).click();
    const pane = page.locator('.view-pane:not([hidden])');
    await expect(pane.getByText('On the calendar', { exact: true })).toHaveCount(1);
    await expect(pane.getByText(/Darvo|Prime Vault rotation/)).toHaveCount(0);
    const link = pane.getByRole('button', { name: 'Open calendar' });
    await link.focus();
    await page.keyboard.press('Enter');
    await expect(nav(/^Calendar$/)).toHaveAttribute('aria-current', 'page');
    // A view opened from the keyboard takes the focus to its heading.
    await expect.poll(() => page.evaluate(() => document.activeElement?.id)).toBe('calendar-title');
  }
});

/** The session-sets preview, with a rotation and a visit under way that both sell `held`. */
async function selling(page: Page, held: string) {
  const name = held[0].toUpperCase() + held.slice(1).replace('_prime_set', '');
  await page.clock.install({ time: taken });
  await page.route('**/market.json', async (route) => {
    const response = await route.fetch();
    const market = await response.json();
    const from = new Date(taken.getTime() - 86_400_000).toISOString();
    const to = new Date(taken.getTime() + 20 * 86_400_000).toISOString();
    market.calendar.resurgence = [];
    market.calendar.resurgence_current = { from, to, frames: [held], sets: [held] };
    // DE's list of the same rotation, all of it matched.
    market.de.vault_rotation = [{ activation: from, expiry: to, items: [`/Lotus/StoreItems/Weapons/${name}Prime`] }];
    market.baro = { activation: from, expiry: to, location: 'Sample Relay', inventory_for: from, inventory: [{ item: 'Held', slug: held.replace(/_set$/, '_barrel'), ducats: 1, credits: 1 }] };
    await route.fulfill({ response, json: market });
  });
  await page.goto('/?preview-desktop&sample=session-sets');
  return {
    nav: (name: RegExp) => page.locator('.sidebar').getByRole('button', { name }),
    pane: page.locator('.view-pane:not([hidden])'),
  };
}

test('Baro and Routines count the calendar dates that touch held items', async ({ page }) => {
  const { nav, pane } = await selling(page, 'akbolto_prime_set');
  // The Baro page already shows his visit, so its link leaves that out.
  await nav(/^Baro/).click();
  await expect(pane.getByText('On the calendar · 1 date affects items you hold')).toBeVisible();
  await nav(/^Routines/).click();
  await expect(pane.getByText('On the calendar · 2 dates affect items you hold')).toBeVisible();
  await pane.getByRole('button', { name: 'Open calendar' }).click();
  await expect(page.getByRole('button', { name: /Prime Resurgence: Akbolto Prime/ })).toContainText(/You hold \d affected item/);
  // A kind hidden in the Calendar is not counted beside its link either.
  await page.getByRole('checkbox', { name: 'Prime Resurgence' }).uncheck();
  await nav(/^Baro/).click();
  await expect(pane.getByText('On the calendar', { exact: true })).toBeVisible();
});

test('dates that touch nothing held add no count', async ({ page }) => {
  const { nav, pane } = await selling(page, 'nidus_prime_set');
  await nav(/^Calendar/).click();
  await page.getByRole('button', { name: /Prime Resurgence: Nidus Prime/ }).click();
  await expect(page.getByText('Nothing you hold is affected.')).toBeVisible();
  await nav(/^Routines/).click();
  await expect(pane.getByText('On the calendar', { exact: true })).toBeVisible();
});

test('before any scan the calendar asks for one instead of saying nothing is held', async ({ page }) => {
  await page.clock.install({ time: taken });
  await page.goto('/?preview-desktop');
  await page.getByRole('button', { name: /Settings/ }).first().click();
  const nav = (name: RegExp) => page.locator('.sidebar').getByRole('button', { name });
  await nav(/^Calendar/).click();
  const rotation = page.getByRole('button', { name: /Prime Resurgence/ }).first();
  await expect(rotation).toContainText('scan to check');
  await rotation.click();
  await expect(page.getByText('No scanned inventory, so we can’t say what this touches.')).toBeVisible();
  await expect(page.getByText('Nothing you hold is affected.')).toHaveCount(0);
  await nav(/^Routines/).click();
  await expect(page.locator('.view-pane:not([hidden])').getByText('On the calendar', { exact: true })).toBeVisible();
});

test('Meta Drift sits in Library and is found the ways it was before', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  const groups = page.locator('.sidebar .nav-group');
  const labels = (group: number) => groups.nth(group).locator('.nav-item .label').allTextContents();
  await expect(groups.nth(2).locator('.nav-label')).toHaveText('Library');
  expect(await labels(2)).toEqual(['Meta Drift', 'FAQ', 'Settings']);
  expect(await labels(0)).not.toContain('Meta Drift');
  await page.keyboard.press('Control+k');
  await page.getByRole('combobox', { name: 'Find a view' }).fill('drift');
  await expect(page.getByRole('option')).toHaveText(['Meta Drift']);
  await page.keyboard.press('Enter');
  await expect(page.locator('main h2:visible').first()).toHaveText('Meta Drift');
  await groups.nth(2).getByRole('button', { name: /^FAQ/ }).click();
  await groups.nth(2).getByRole('button', { name: /^Meta Drift/ }).click();
  await expect(page.locator('main h2:visible').first()).toHaveText('Meta Drift');
});

test('a kind filter answers a click with motion, keeps its place and selects no text', async ({ page }) => {
  await page.clock.setFixedTime(new Date('2026-12-28T12:00:00Z'));
  await page.setViewportSize({ width: 1360, height: 900 });
  await page.goto('/?preview-desktop&sample');
  await page.locator('.nav-item', { hasText: 'Calendar' }).click();
  const routines = page.locator('.kind', { hasText: 'My routines' });
  await expect(routines).toBeVisible();
  await expect(page.locator('.tile[data-kind="routine"]').first()).toBeVisible();
  await page.waitForTimeout(700);
  const places = () => page.locator('.kind').evaluateAll((all) => all.map((el) => { const r = el.getBoundingClientRect(); return `${r.x},${r.y},${r.width}`; }));
  const before = await places();
  const moving = await routines.evaluate(async (label) => {
    (label as HTMLElement).click();
    await new Promise(requestAnimationFrame);
    await new Promise(requestAnimationFrame);
    const names = (el: Element) => el.getAnimations({ subtree: true }).map((a) => (a as CSSTransition).transitionProperty ?? 'glide');
    return { filter: names(label), tiles: [...document.querySelectorAll('.tile')].flatMap(names) };
  });
  expect(moving.filter).toEqual(expect.arrayContaining(['background-size', 'clip-path', 'transform']));
  expect(moving.tiles).toContain('glide');
  await expect(page.locator('.tile[data-kind="routine"]')).toHaveCount(0);
  await routines.dblclick();
  expect(await page.evaluate(() => String(getSelection()))).toBe('');
  await expect(routines.locator('input')).not.toBeChecked();
  expect(await places()).toEqual(before);
});

test('ticking a box under reduced motion is immediate', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/?preview-desktop&sample');
  await page.locator('.nav-item', { hasText: 'Calendar' }).click();
  const filter = page.locator('.kind').first();
  await filter.click();
  expect(await filter.evaluate((el) => el.getAnimations({ subtree: true }).length)).toBe(0);
  await expect(filter.locator('input')).not.toBeChecked();
});

test('forced colours keep a kind filter still and its frame whole', async ({ page }) => {
  await page.emulateMedia({ forcedColors: 'active' });
  await page.goto('/?preview-desktop&sample');
  await page.locator('.nav-item', { hasText: 'Calendar' }).click();
  const filter = page.locator('.kind').first();
  await filter.click();
  expect(await filter.evaluate((el) => el.getAnimations({ subtree: true }).length)).toBe(0);
  expect(await filter.evaluate((el) => getComputedStyle(el, '::before').content)).toBe('none');
});
