import { expect, test, type Page } from '@playwright/test';
import type { View } from '../../src/desktop/selling/filters.svelte';

const CRASHED = '/?preview-desktop&sample=crash';

test('a crash notice opens the normal report and leaves focus in the view', async ({ page }) => {
  await page.goto(CRASHED);
  const notice = page.getByTestId('crash-notice');
  await notice.getByRole('button', { name: 'Review report' }).click();
  const dialog = page.getByRole('dialog', { name: 'Send feedback' });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText('crash.panic', { exact: true })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toBeHidden();
  await expect(notice).toBeHidden();
  expect(await page.evaluate(() => document.activeElement?.closest('main')?.id)).toBe('workspace');
});

test('a view that cannot be drawn keeps navigation and can be tried again', async ({ page }) => {
  let changed = 0;
  await page.route(/LedgerPanel\.svelte(\?.*)?$/, async (route) => {
    const response = await route.fetch();
    const source = await response.text();
    const body = source.replace(/function LedgerPanel\(\$\$anchor, \$\$props\) \{/, (start) => {
      changed++;
      return `${start} if (!window.__ledgerWorks) throw new Error('drawing failed');`;
    });
    await route.fulfill({ response, body });
  });
  await page.goto('/?preview-desktop&sample');
  const ledger = page.locator('.nav-item', { hasText: 'Ledger' });
  await ledger.click();
  const failed = page.getByTestId('workspace-failed');
  await expect(failed).toBeVisible();
  expect(changed).toBe(1);
  await expect(ledger).toBeVisible();
  await failed.getByRole('button', { name: 'Report a bug' }).click();
  await expect(page.getByRole('dialog', { name: 'Send feedback' })).toBeVisible();
  await page.keyboard.press('Escape');
  // Another view works, and does not draw the broken one behind it.
  await page.locator('.nav-item', { hasText: 'Meta Drift' }).click();
  await expect(failed).toBeHidden();
  await expect(page.locator('main h2:visible').first()).toHaveText('Meta Drift');
  await ledger.click();
  await expect(failed).toBeVisible();
  await page.evaluate(() => Object.assign(window, { __ledgerWorks: true }));
  await failed.getByRole('button', { name: 'Try again' }).click();
  await expect(failed).toBeHidden();
  await expect(page.locator('main h2:visible').first()).toHaveText('Ledger');
  expect(await page.evaluate(() => document.activeElement?.id)).toBe('workspace');
});

for (const colorScheme of ['light', 'dark'] as const) {
  test(`a failed start is explained in ${colorScheme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    await page.setViewportSize({ width: 320, height: 480 });
    await page.route(/DesktopShell\.svelte(\?.*)?$/, (route) => route.abort());
    await page.goto('/?preview-desktop');
    const failure = page.getByTestId('startup-failure');
    await expect(failure.getByRole('heading')).toHaveText('TennoWorth could not start');
    await expect(failure.getByRole('button', { name: 'Try again' })).toBeFocused();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  });
}

// The views built on prices wait behind one gate in the shell: a market on its
// way is loading, a failed one offers the reload, and with no scan the market
// is not on its way, so each view shows its own empty state.
test('market views wait for the market, offer its reload, and are empty without a scan', async ({ page }) => {
  let release!: () => void;
  const held = new Promise<void>((resolve) => { release = resolve; });
  await page.route('**/market.json', async (route) => { await held; await route.continue(); });
  await page.goto('/?preview-desktop&sample');
  const nav = page.locator('.sidebar');
  await nav.getByRole('button', { name: /^Relics/ }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Loading market prices' })).toBeVisible();
  await expect(page.getByText('No relics in your inventory.')).toHaveCount(0);
  release();
  await expect(page.getByRole('status').filter({ hasText: 'Loading market prices' })).toHaveCount(0);

  await page.unroute('**/market.json');
  await page.route('**/market.json', (route) => route.fulfill({ status: 503, body: 'offline' }));
  await page.goto('/?preview-desktop&sample');
  await nav.getByRole('button', { name: /^Relics/ }).click();
  await expect(page.getByRole('alert')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Reload market', exact: true })).toBeVisible();

  await page.unroute('**/market.json');
  await page.goto('/?preview-desktop&sample');
  await nav.getByRole('button', { name: /^Settings/ }).click();
  await page.getByRole('button', { name: 'Refresh ▾', exact: true }).click();
  await page.getByRole('button', { name: 'Clear…', exact: true }).click();
  await page.getByRole('button', { name: 'Clear saved scan', exact: true }).click();
  await nav.getByRole('button', { name: /^Relics/ }).click();
  await expect(page.getByText('No relics in your inventory.')).toBeVisible();
  await expect(page.getByRole('status').filter({ hasText: /Loading/ })).toHaveCount(0);
});

// With no owned row placed, the sidebar count is unknown under every preset:
// a preset that shows only rows it can count must not turn it into a number.
test('the sidebar sell count stays unknown under every preset when no copies are placed', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=empty');
  const badge = page.locator('.sidebar').getByRole('button', { name: /^Opportunities/ }).locator('.badge');
  await expect(badge).toHaveText('-');
  for (const preset of ['Sets', 'Vaulted', 'Ducats', 'Default']) {
    await page.getByRole('button', { name: preset, exact: true }).click();
    await expect(badge).toHaveText('-');
  }
  // A filter that leaves no rows at all still says nothing about the count.
  await page.locator('details.filter-disclosure > summary').click();
  await page.getByRole('spinbutton', { name: /Min avg price/ }).fill('100000');
  await expect(page.locator('main.workspace tbody tr')).toHaveCount(0);
  await expect(badge).toHaveText('-');
});

// Offline on first run: the calendar does not wait on a market that failed.
// It shows the failure with its reload, and the player's routines under it.
test('an offline first-run calendar shows the failure and the routines instead of waiting', async ({ page }) => {
  await page.route('**/market.json', (route) => route.fulfill({ status: 503, body: 'offline' }));
  await page.route('**/announcements.json', (route) => route.fulfill({ status: 503, body: 'offline' }));
  await page.goto('/?preview-desktop');
  await page.getByRole('button', { name: /Settings/ }).first().click();
  await page.locator('.sidebar').getByRole('button', { name: /^Calendar/ }).click();
  await expect(page.getByRole('heading', { name: 'Calendar', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Reload market', exact: true })).toBeVisible();
  await expect(page.getByText(/Daily reset/).first()).toBeVisible();
  await expect(page.getByRole('status').filter({ hasText: 'Loading the calendar' })).toHaveCount(0);
});

/** The desktop's settings store as the last run left it. */
const openedLastOn = (page: Page, view: string) => page.addInitScript((saved) => {
  type Invoke = (command: string, args?: { key?: string }) => Promise<unknown>;
  type Runtime = { invoke?: Invoke; core?: { invoke: Invoke } };
  const seeded = (invoke: Invoke): Invoke => (command, args) => command === 'get_setting' && args?.key === 'view' ? Promise.resolve(saved) : invoke(command, args);
  for (const key of ['__TAURI_INTERNALS__', '__TAURI__']) {
    let value: Runtime | undefined;
    Object.defineProperty(window, key, {
      configurable: true,
      get: () => value,
      set: (next?: Runtime) => {
        value = next && { ...next, ...(next.invoke ? { invoke: seeded(next.invoke) } : {}), ...(next.core ? { core: { ...next.core, invoke: seeded(next.core.invoke) } } : {}) };
      },
    });
  }
}, view);

// The app reopens on its last page, so a page that fails while the app starts
// would lock the player out of every start after it. Meta Drift once did.
const PAGES: Record<View, string> = {
  sell: 'Sell', session: 'Trade Session', sets: 'Set picks', relics: 'Relics', rivens: 'Rivens', baro: 'Baro', routines: 'Routines',
  calendar: 'Calendar', meta: 'Meta Drift', orders: 'My orders', watches: 'Price watches', ledger: 'Ledger', notifications: 'Notifications', install: 'FAQ', settings: 'Settings',
};
for (const [view, name] of Object.entries(PAGES)) {
  test(`the app starts on ${view} when it was the last page open`, async ({ page }) => {
    await openedLastOn(page, view);
    await page.goto('/?preview-desktop&sample');
    const current = page.locator('.sidebar [aria-current="page"]');
    await expect(current).toHaveCount(1);
    await expect(current).toHaveText(new RegExp(`^\\s*${name}`));
    await expect(page.getByTestId('startup-failure')).toHaveCount(0);
    await expect(page.getByTestId('workspace-failed')).toHaveCount(0);
    await expect(page.getByTestId('skipped-page-notice')).toHaveCount(0);
  });
}

test('Meta Drift survives a start in Gaming Mode', async ({ page }) => {
  await openedLastOn(page, 'meta');
  await page.goto('/?preview-desktop&gaming&sample');
  await page.getByRole('tab', { name: 'Setup' }).click();
  await page.getByRole('button', { name: /Use desktop layout/ }).click();
  const item = page.locator('.sidebar').getByRole('button', { name: /^Meta Drift/ });
  await expect(item).toHaveAttribute('aria-current', 'page');
  await expect(page.locator('main h2:visible').first()).toHaveText('Meta Drift');
});

/** Break the shell while it starts on Meta Drift, as a real early read did. */
async function breakMetaDrift(page: Page): Promise<() => number> {
  let changed = 0;
  await page.route(/DesktopShell\.svelte(\?.*)?$/, async (route) => {
    const response = await route.fetch();
    const body = (await response.text()).replace(/if \((?=[^\n]*filters\.view[^\n]*["']meta["'])/, (found) => {
      changed++;
      return `if (filters.view === 'meta') throw new Error('Meta Drift is broken');\n${found}`;
    });
    await route.fulfill({ response, body });
  });
  return () => changed;
}
const stored = (page: Page, key: string) => page.evaluate((name) => localStorage.getItem(name), key);

for (const [layout, query, width, height] of [['desktop', '', 320, 480], ['desktop', '', 1280, 800], ['gaming', '&gaming', 1280, 800]] as const) {
  test(`a page that breaks the start is skipped once, in the ${layout} layout at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    const changed = await breakMetaDrift(page);
    await page.goto(`/?preview-desktop${query}`);
    const notice = page.getByTestId('skipped-page-notice');
    await expect(page.getByTestId('desktop-mode').or(page.locator('.gaming')).first()).toBeVisible();
    expect(changed()).toBe(1);
    await expect(notice).toHaveCount(0);

    await page.evaluate(() => localStorage.setItem('view', 'meta'));
    await page.reload();
    const failure = page.getByTestId('startup-failure');
    await expect(failure).toBeVisible();
    await expect.poll(() => stored(page, 'failed-start')).toBe('meta');
    expect(await stored(page, 'view')).toBe('meta');

    await failure.getByRole('button', { name: 'Try again' }).click();
    await expect(notice).toContainText('could not start last time with Meta Drift open, so it opened Sell instead');
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await expect.poll(() => stored(page, 'failed-start')).toBe('');
    expect(await stored(page, 'view')).toBe('sell');
    await notice.getByRole('button', { name: 'Dismiss' }).click();
    await expect(notice).toHaveCount(0);

    await page.reload();
    await expect(page.getByTestId('desktop-mode').or(page.locator('.gaming')).first()).toBeVisible();
    await expect(notice).toHaveCount(0);
  });
}

/** Add an effect to the shell, which runs right after it is drawn. */
const shellEffect = (page: Page, body: string) => page.route(/DesktopShell\.svelte(\?.*)?$/, async (route) => {
  const response = await route.fetch();
  const source = await response.text();
  const at = source.lastIndexOf('$.user_effect(');
  expect(at).toBeGreaterThan(0);
  await route.fulfill({ response, body: `${source.slice(0, at)}$.user_effect(() => { ${body} });\n${source.slice(at)}` });
});

test('an error in the first moments after drawing is a failed start too', async ({ page }) => {
  await shellEffect(page, "if (filters.view === 'meta') throw new Error('broke right after drawing');");
  await page.goto('/?preview-desktop');
  await expect(page.getByTestId('desktop-mode')).toBeVisible();
  await page.evaluate(() => localStorage.setItem('view', 'meta'));
  await page.reload();
  const failure = page.getByTestId('startup-failure');
  await expect(failure).toBeVisible();
  await expect(page.getByTestId('desktop-mode')).toHaveCount(0);
  await expect.poll(() => stored(page, 'failed-start')).toBe('meta');
  await failure.getByRole('button', { name: 'Try again' }).click();
  await expect(page.getByTestId('skipped-page-notice')).toBeVisible();
});

test('an error on a page opened later is not a failed start', async ({ page }) => {
  await shellEffect(page, "if (filters.view === 'ledger') { window.__broke = true; throw new Error('broke while running'); }");
  await page.goto('/?preview-desktop&sample');
  await page.locator('.nav-item', { hasText: 'Ledger' }).click();
  await expect.poll(() => page.evaluate(() => '__broke' in window)).toBe(true);
  await page.waitForTimeout(500);
  await expect(page.getByTestId('startup-failure')).toHaveCount(0);
  await expect(page.getByTestId('desktop-mode')).toBeVisible();
});

test('closing, reloading or failing after the start keeps the stored page', async ({ page }) => {
  await page.goto('/?preview-desktop');
  await expect(page.getByTestId('desktop-mode')).toBeVisible();
  await page.evaluate(() => localStorage.setItem('view', 'ledger'));
  for (let i = 0; i < 2; i++) {
    await page.reload();
    await expect(page.locator('main h2:visible').first()).toHaveText('Ledger');
    await page.evaluate(() => { setTimeout(() => { throw new Error('broke while running'); }); });
  }
  // A start that is cut off while it still loads is not a failed one, though
  // WebKit then reports its loads as failed.
  let held = 0;
  const hold = /DesktopShell\.svelte(\?.*)?$/;
  await page.route(hold, () => { held++; });
  for (let i = 1; i <= 3; i++) {
    await page.reload({ waitUntil: 'commit' });
    await expect.poll(() => held).toBe(i);
  }
  await page.unroute(hold);
  await page.reload();
  await expect(page.locator('main h2:visible').first()).toHaveText('Ledger');
  expect(await stored(page, 'failed-start')).toBeNull();
  await expect(page.getByTestId('skipped-page-notice')).toHaveCount(0);
});

for (const colorScheme of ['light', 'dark'] as const) {
  test(`a failed start offers the known update in ${colorScheme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    await page.setViewportSize({ width: 320, height: 480 });
    await page.route(/DesktopShell\.svelte(\?.*)?$/, (route) => route.abort());
    await page.goto('/?preview-desktop&sample=update-signature');
    const failure = page.getByTestId('startup-failure');
    await expect(failure.getByRole('status')).toContainText('Version next-preview is available');
    await expect(failure.getByText('https://github.com/tennoworth/tennoworth/releases/latest', { exact: true })).toBeVisible();
    const install = failure.getByRole('button', { name: 'Install update' });
    await install.press('Enter');
    await expect(failure.getByRole('status')).toContainText('Install it by hand');
    await expect(install).toBeFocused();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  });
}
