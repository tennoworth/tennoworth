// Watches and Ledger in the controller layout, and the View button opening an
// item's details with the same copy actions as the desktop layout. The pad is
// a stand-in Gamepad, since X and View have no keyboard equivalent.
import { expect, test, type Page } from '@playwright/test';

const A = 0;
const X = 2;
const VIEW = 8;

async function withPad(page: Page) {
  await page.addInitScript(() => {
    const buttons = Array.from({ length: 17 }, () => ({ pressed: false, touched: false, value: 0 }));
    (window as unknown as { __pad: typeof buttons }).__pad = buttons;
    Object.defineProperty(navigator, 'getGamepads', {
      configurable: true,
      value: () => [{ connected: true, buttons, axes: [0, 0, 0, 0], mapping: 'standard', id: 'test pad', index: 0 }],
    });
  });
  // The app reads the pad once per frame, and a slow software-rendered frame
  // can outlast a fixed hold; two frames guarantee one read in each state.
  const frames = () => page.evaluate(() => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
  return async (button: number) => {
    await page.evaluate((b) => { (window as unknown as { __pad: { pressed: boolean }[] }).__pad[b]!.pressed = true; }, button);
    await frames();
    await page.evaluate((b) => { (window as unknown as { __pad: { pressed: boolean }[] }).__pad[b]!.pressed = false; }, button);
    await frames();
  };
}

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} gaming layout: Watches, Ledger and item details on the pad`, async ({ page }, testInfo) => {
    const press = await withPad(page);
    await page.emulateMedia({ colorScheme: theme });
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto('/?preview-desktop&gaming&sample=session');
    await expect(page.getByRole('tab')).toHaveText(['Sell now', 'Rewards', 'Orders', 'Watches', 'Ledger', 'Setup']);
    const fits = async () => {
      const legend = (await page.locator('.gm-legend').boundingBox())!;
      expect(legend.y + legend.height).toBeLessThanOrEqual(800);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1)).toBe(true);
    };

    // Watches: one row per watch, its rule and today's price, X checks them all.
    for (let i = 0; i < 3; i++) await page.keyboard.press('PageDown');
    await expect(page.getByRole('tab', { name: 'Watches' })).toHaveAttribute('aria-selected', 'true');
    const watch = page.getByRole('button', { name: 'Remove Pyrana Prime Set' });
    await expect(watch).toBeFocused();
    await expect(watch).toContainText('Lowest ask ≤ 70p');
    await expect(watch).toContainText('76');
    await expect(page.locator('.gm-legend')).toContainText('Check now');
    await expect(page.locator('.gm-legend')).toContainText('Details');
    await fits();
    await page.screenshot({ path: testInfo.outputPath(`gaming-watches-${theme}.png`) });
    await press(X);
    await expect(page.getByText('No watch is satisfied right now.')).toBeVisible();

    // View opens the item's details with Copy name ready under A.
    await press(VIEW);
    const viewer = page.locator('dialog.item-art-viewer');
    await expect(viewer).toBeVisible();
    await expect(viewer).toHaveAttribute('aria-label', 'Pyrana Prime Set');
    const copyName = viewer.getByRole('button', { name: 'Copy name' });
    await expect(copyName).toBeFocused();
    // A pad press is not a user gesture to WebKit, so the copy must take the native route.
    await press(A);
    await expect(viewer.getByText('Name copied. Paste it into trade chat.')).toBeVisible();
    expect(await page.evaluate(() => (globalThis as { __previewCopied?: string }).__previewCopied)).toBe('Pyrana Prime Set');
    const frame = (await viewer.boundingBox())!;
    expect(frame.y + frame.height).toBeLessThanOrEqual(800);
    await page.screenshot({ path: testInfo.outputPath(`gaming-details-${theme}.png`) });
    await page.keyboard.press('Escape');
    await expect(viewer).toBeHidden();
    await expect(watch).toBeFocused();

    // A arms Remove and leaving the row disarms it; A twice removes.
    await page.keyboard.press('Enter');
    await expect(page.getByRole('button', { name: 'Confirm removing Pyrana Prime Set' })).toContainText('Confirm');
    await page.keyboard.press('PageDown');
    await page.keyboard.press('PageUp');
    await expect(watch).toBeFocused();
    await expect(watch).toContainText('Remove');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Enter');
    await expect(page.getByText('No price watches yet.', { exact: false })).toBeVisible();
    await expect(page.getByText('Stopped watching Pyrana Prime Set.')).toBeVisible();

    // Ledger: the week's totals, the trade's parts read as the set, and the row
    // takes the cursor so View can open its item.
    await page.keyboard.press('PageDown');
    await expect(page.getByRole('tab', { name: 'Ledger' })).toHaveAttribute('aria-selected', 'true');
    await expect(page.getByText('This week · sold 90p · bought 0p · net +90p')).toBeVisible();
    const trade = page.locator('.gm-pane:not([hidden]) .gm-row').first();
    await expect(trade).toBeFocused();
    await expect(trade).toContainText('Pyrana Prime Set');
    await expect(trade).toContainText('Barrel, Blueprint, Receiver');
    await expect(trade).toContainText('to Sample trading partner with a long name');
    await expect(trade).toContainText('+90');
    await fits();
    await page.screenshot({ path: testInfo.outputPath(`gaming-ledger-${theme}.png`) });
    await press(VIEW);
    await expect(viewer).toHaveAttribute('aria-label', 'Pyrana Prime Set');
    await page.keyboard.press('Escape');
    await expect(trade).toBeFocused();

    // Setup has no items, so View does nothing there and the legend says so.
    await page.keyboard.press('PageDown');
    await expect(page.locator('.gm-legend')).not.toContainText('Details');
    await press(VIEW);
    await expect(viewer).toBeHidden();
  });
}

test('gaming layout: Ledger says it lists only the newest trades', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/?preview-desktop&sample=long-history&gaming');
  await page.getByRole('tab', { name: 'Ledger' }).click();
  await expect(page.locator('.gm-pane:not([hidden]) .gm-row')).toHaveCount(50);
  await expect(page.getByText('Showing the newest 50 trades; the desktop layout lists them all.')).toBeVisible();
});

// A pick opened from the pad must be sendable as it stands: its rows once
// lacked the inventory snapshot, so every review said the inventory had
// changed and kept Send disabled. It starts at every copy the pick quoted.
test('gaming layout: a Sell pick opens a review that can send every copy', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/?preview-desktop&gaming&sample');
  const pick = page.locator('.gm-row').first();
  const each = /^(\d+) × (\d+)p each$/;
  await expect(pick.locator('.gm-figs .gm-sub')).toHaveText(each);
  const quote = (await pick.locator('.gm-figs .gm-sub').textContent())!.match(each)!;
  await pick.click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByText(/Inventory changed/)).toHaveCount(0);
  await expect(dialog.getByRole('button', { name: 'Send 1 listing' })).toBeEnabled();
  await expect(dialog.getByRole('spinbutton', { name: /quantity/i }).first()).toHaveValue(quote[1]!);
  await expect(dialog.getByRole('spinbutton', { name: /price/i }).first()).toHaveValue(quote[2]!);
});

// Without the prime calendar advice the picks include rows it would hold. The
// desktop layout warns with Retry; the pad layout listed them with no sign.
async function refuseAdvice(page: Page) {
  await page.addInitScript(() => {
    const w = globalThis as unknown as Record<string, unknown> & { __refuseAdvice: boolean; __refused: number; __holdAdvice: boolean; __release: () => void };
    w.__refuseAdvice = true;
    w.__refused = 0;
    // Held refusals wait for __release(), so a test can act while one runs.
    w.__holdAdvice = false;
    const held: (() => void)[] = [];
    w.__release = () => { for (const fail of held.splice(0)) fail(); };
    type Invoke = (cmd: string, args?: { request?: { operation?: string } }) => Promise<unknown>;
    const refuses = (cmd: string, args?: { request?: { operation?: string } }) =>
      w.__refuseAdvice && cmd === 'evaluate_domain' && args?.request?.operation === 'advisor';
    const refusing = (invoke: Invoke): Invoke => (cmd, args) => {
      if (!refuses(cmd, args)) return invoke(cmd, args);
      w.__refused += 1;
      if (w.__holdAdvice) return new Promise((_, fail) => held.push(() => fail('history unavailable')));
      return Promise.reject('history unavailable');
    };
    for (const key of ['__TAURI_INTERNALS__', '__TAURI__']) {
      let value: { invoke?: Invoke; core?: { invoke: Invoke } } | undefined;
      Object.defineProperty(w, key, {
        configurable: true,
        get: () => value,
        set: (next: typeof value) => {
          if (next?.invoke) next.invoke = refusing(next.invoke);
          if (next?.core) next.core.invoke = refusing(next.core.invoke);
          value = next;
        },
      });
    }
  });
}

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} gaming layout: Sell now says when the prime calendar advice failed and retries it`, async ({ page }, testInfo) => {
    await refuseAdvice(page);
    await page.emulateMedia({ colorScheme: theme });
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto('/?preview-desktop&gaming&sample');
    const notice = page.locator('.gm-pane:not([hidden]) .gm-notice').filter({ hasText: 'Prime calendar advice unavailable' });
    await expect(notice).toContainText('Prime calendar advice unavailable: history unavailable');
    // A opens the top pick; Retry is one move up.
    const first = page.locator('.gm-row').first();
    await expect(first).toBeFocused();
    await page.keyboard.press('ArrowUp');
    await expect(notice.getByRole('button', { name: 'Retry calculations' })).toBeFocused();
    const legend = (await page.locator('.gm-legend').boundingBox())!;
    expect(legend.y + legend.height).toBeLessThanOrEqual(800);
    await page.screenshot({ path: testInfo.outputPath(`gaming-advice-failed-${theme}.png`) });
    // A retry that fails again keeps the notice, and the focus on Retry: the
    // notice no longer drops out while the retry runs and hands focus to a pick.
    const refused = () => page.evaluate(() => (globalThis as unknown as { __refused: number }).__refused);
    const before = await refused();
    const retry = await notice.getByRole('button', { name: 'Retry calculations' }).elementHandle();
    await page.keyboard.press('Enter');
    await expect.poll(refused).toBeGreaterThan(before);
    await expect.poll(() => page.evaluate(() => document.querySelector('.gm-pane:not([hidden]) .gm-row') !== null)).toBe(true);
    expect(await retry!.evaluate((button) => button.isConnected && document.activeElement === button)).toBe(true);
    await page.evaluate(() => { (globalThis as unknown as { __refuseAdvice: boolean }).__refuseAdvice = false; });
    await notice.getByRole('button', { name: 'Retry calculations' }).click();
    await expect(notice).toHaveCount(0);
  });
}

// A second press on Retry while its retry runs would bump the calculation
// epoch and restart the run in flight. Both layouts' Retry says it is
// retrying, keeps the focus and starts no second advice run.
type Held = { __refused: number; __holdAdvice: boolean; __release: () => void };
for (const layout of ['gaming', 'desktop'] as const) {
  test(`${layout} layout: Retry ignores a second press while its retry runs`, async ({ page }) => {
    await refuseAdvice(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto(layout === 'gaming' ? '/?preview-desktop&gaming&sample' : '/?preview-desktop&sample');
    const notice = page.locator(layout === 'gaming' ? '.gm-pane:not([hidden]) .gm-notice' : '.ui-notice').filter({ hasText: 'Prime calendar advice unavailable' });
    const retry = notice.getByRole('button', { name: 'Retry calculations' });
    await expect(retry).toBeVisible();
    await retry.focus();
    await page.evaluate(() => { (globalThis as unknown as Held).__holdAdvice = true; });
    const refused = () => page.evaluate(() => (globalThis as unknown as Held).__refused);
    const before = await refused();
    await page.keyboard.press('Enter');
    const busy = notice.getByRole('button', { name: 'Retrying…' });
    await expect(busy).toHaveAttribute('aria-disabled', 'true');
    await expect(busy).toBeFocused();
    await expect.poll(refused).toBeGreaterThan(before);
    await page.evaluate(() => new Promise((done) => setTimeout(done, 200)));
    const once = await refused();
    await page.keyboard.press('Enter');
    await busy.click({ force: true });
    await page.evaluate(() => new Promise((done) => setTimeout(done, 200)));
    expect(await refused()).toBe(once);
    await page.evaluate(() => { const w = globalThis as unknown as Held; w.__holdAdvice = false; w.__release(); });
    await expect(retry).toBeFocused();
  });
}

// With the Sell / Wait preset the advice is the calculation itself: Sell now
// says the calculation failed, rather than warning about picks it does not
// have above a wait that never ends.
test('gaming layout: the Sell / Wait preset shows its failed calculation, not the advice warning', async ({ page }) => {
  await refuseAdvice(page);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/?preview-desktop&gaming&sample');
  await page.getByRole('tab', { name: 'Setup' }).click();
  await page.getByRole('button', { name: /Use desktop layout/ }).click();
  await page.getByRole('button', { name: 'Sell / Wait', exact: true }).click();
  await page.locator('.sidebar').getByRole('button', { name: /^Settings/ }).click();
  await page.getByRole('button', { name: 'Use controller layout' }).click();
  const pane = page.locator('.gm-pane:not([hidden])');
  await expect(pane.getByRole('alert')).toContainText('Sale calculations unavailable: history unavailable');
  await expect(pane.getByText('Prime calendar advice unavailable', { exact: false })).toHaveCount(0);
  await expect(pane.getByText('Working out what sells…')).toHaveCount(0);
});

// Stepping to Orders never puts a dialog in front of the pad: a saved sign-in
// that opens shows the listings with no press, and one that cannot be opened
// leaves Unlock and Sign in again on the section.
test('gaming layout: Orders opens the saved sign-in quietly, and offers the steps when it cannot', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/?preview-desktop&gaming&sample=keyring-unavailable');
  await page.getByRole('tab', { name: 'Orders' }).click();
  const orders = page.locator('.gm-pane:not([hidden])');
  await expect(orders.getByText('Unlock warframe.market to see your listings.')).toBeVisible();
  await expect(orders.getByRole('button', { name: 'Unlock warframe.market' })).toBeVisible();
  await expect(orders.getByRole('button', { name: 'Sign in again' })).toBeVisible();
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  await page.goto('/?preview-desktop&gaming&sample=locked');
  await page.getByRole('tab', { name: 'Orders' }).click();
  await expect(orders.locator('.gm-row').first()).toBeVisible();
  await expect(orders.getByText('Unlock warframe.market to see your listings.')).toHaveCount(0);
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  // A saved sign-in nothing can open is removed natively: the section then
  // offers Sign in, not an Unlock that cannot work.
  await page.goto('/?preview-desktop&gaming&sample=locked');
  // The preview installs its IPC as the app starts; wrap it once it is there.
  await expect(page.getByRole('tab', { name: 'Orders' })).toBeVisible();
  await page.evaluate(() => {
    const runtime = globalThis as typeof globalThis & {
      __TAURI__?: { core?: { invoke?: (command: string, args?: Record<string, unknown>) => Promise<unknown> } };
      __TAURI_INTERNALS__?: { invoke?: (command: string, args?: Record<string, unknown>) => Promise<unknown> };
    };
    const original = runtime.__TAURI__?.core?.invoke;
    if (!original || !runtime.__TAURI__?.core || !runtime.__TAURI_INTERNALS__) return;
    let gone = false;
    const unopenable = (command: string, args?: Record<string, unknown>) => {
      if (command === 'unlock_jwt') { gone = true; return Promise.reject({ code: 'needs_login', message: 'Sign in to warframe.market.' }); }
      if (command === 'wfm_auth_status' && gone) return Promise.resolve({ logged_in: false, unlocked: false });
      return original(command, args);
    };
    runtime.__TAURI__.core.invoke = unopenable;
    runtime.__TAURI_INTERNALS__.invoke = unopenable;
  });
  await page.getByRole('tab', { name: 'Orders' }).click();
  await expect(orders.getByText('Sign in to warframe.market to see your listings.')).toBeVisible();
  await expect(orders.getByRole('button', { name: 'Sign in to warframe.market' })).toBeVisible();
  await expect(page.locator('dialog[open]')).toHaveCount(0);
});
