import { expect, test, type Page } from '@playwright/test';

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
// would lock the player out of every start after it.
test('Meta Drift is still the page the app opens on, and survives Gaming Mode', async ({ page }) => {
  await openedLastOn(page, 'meta');
  await page.goto('/?preview-desktop&gaming&sample');
  await page.getByRole('tab', { name: 'Setup' }).click();
  await page.getByRole('button', { name: /Use desktop layout/ }).click();
  const item = page.locator('.sidebar').getByRole('button', { name: /^Meta Drift/ });
  await expect(item).toHaveAttribute('aria-current', 'page');
  await expect(page.locator('main h2:visible').first()).toHaveText('Meta Drift');
});
