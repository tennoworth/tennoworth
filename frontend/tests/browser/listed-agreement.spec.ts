import { expect, test, type Page } from '@playwright/test';

/**
 * Sell, the navigation and My orders describe the same listings, so what one
 * changes the others say too, without My orders having to be opened first.
 * The preview's account forgets what is sent to it; here it remembers, and
 * `website` changes it as another client would.
 */
async function rememberOrders(page: Page) {
  await page.addInitScript(() => {
    type Order = Record<string, unknown> & { id: string; slug: string; rank?: number | null; side: string };
    type Invoke = (command: string, args?: any) => Promise<any>;
    let orders: Order[] | null = null;
    let made = 0;
    let resumed = false;
    const asked = { fetch_orders: 0, protection_state: 0, failing: false, unseen: false, answered: { fetch_orders: 0, protection_state: 0 } };
    // A listing sent here that reads do not show yet, while `unseen` is set.
    const readBack = () => structuredClone(orders!.filter(o => !asked.unseen || !o.id.startsWith('made-')));
    const listeners = new Map<string, Set<(event: unknown) => void>>();
    Object.assign(window, { asked, website: {
      edit: (slug: string, patch: object) => { for (const o of orders ?? []) if (o.slug === slug) Object.assign(o, patch); },
      add: (slug: string, quantity: number) => { orders = [...orders ?? [], { id: `web-${slug}`, item_id: slug, slug, name: 'Primed Flow', side: 'sell', platinum: 26, quantity, per_trade: null, visible: true, rank: null, subtype: null }]; },
      remove: (slug: string) => { orders = (orders ?? []).filter(o => o.slug !== slug); },
    }, nativeEvent: (name: string, payload: unknown) => listeners.get(name)?.forEach(fn => fn({ payload })) });
    const wrap = (invoke: Invoke): Invoke => async (command, args) => {
      const read = command === 'fetch_orders' || command === 'protection_state' ? command : null;
      if (read) asked[read] += 1;
      if (command === 'wfm_logout') { orders = null; return invoke(command, args); }
      if (!orders && ['fetch_orders', 'protection_state', 'submit_plan'].includes(command)) {
        // A locked or signed-out session has no orders to remember.
        const held = await invoke('fetch_orders').catch(() => null);
        orders = held && structuredClone(held.orders);
      }
      if (command === 'get_pending_plan' && resumed) return null;
      if (!orders) return invoke(command, args);
      // Only these reach the market: native refuses a session that is not open.
      if (read) asked.answered[read] += 1;
      if (command === 'fetch_orders') return { orders: readBack(), unread: [] };
      if (command === 'protection_state') {
        const state = await invoke(command, args);
        // Holdings count these orders, not the preview's own, and a listed copy
        // is no longer free.
        for (const row of Object.values<any>(state.rows)) {
          if (row.own_listed == null) continue;
          const copies = row.free + row.own_listed;
          row.own_listed = readBack().filter(o => o.side === 'sell' && o.slug === row.slug && (o.rank || null) === (row.rank ?? null)).reduce((sum, o) => sum + Number(o.quantity), 0);
          row.free = Math.max(0, copies - row.own_listed);
          const item = row.rank == null ? state.items[row.slug] : null;
          if (item) Object.assign(item, { listed: row.own_listed, available: row.free });
        }
        if (asked.failing) return { ...state, account: { status: 'failed', error: { code: 'wfm', message: 'offline' } } };
        return { ...state, account: { status: 'read', orders: readBack(), unread: [] } };
      }
      if (command === 'resume_pending_plan') {
        resumed = true;
        orders.push({ id: 'resumed', item_id: 'primed_flow', slug: 'primed_flow', name: 'Primed Flow', side: 'sell', platinum: 26, quantity: 2, per_trade: null, visible: false, rank: null, subtype: null });
        return { plan_id: 'preview-plan', results: [{ slug: 'primed_flow', status: 'ok', action: 'created', order_id: 'resumed' }] };
      }
      if (command === 'submit_plan') {
        return { plan_id: 'plan', results: args.items.map((item: any) => {
          const open = orders!.find(o => o.slug === item.slug && (o.rank ?? 0) === (item.rank ?? 0) && o.side === 'sell');
          if (open) { Object.assign(open, { platinum: item.platinum, quantity: item.quantity }); return { slug: item.slug, status: 'ok', action: 'updated', order_id: open.id }; }
          const order = { id: `made-${++made}`, item_id: item.slug, slug: item.slug, name: 'Primed Flow', side: 'sell', platinum: item.platinum, quantity: item.quantity, per_trade: item.per_trade ?? null, visible: false, rank: item.rank ?? null, subtype: item.subtype ?? null };
          orders!.push(order);
          return { slug: item.slug, status: 'ok', action: 'created', order_id: order.id };
        }) };
      }
      if (command === 'update_order') { Object.assign(orders.find(o => o.id === args.orderId)!, args.patch); return { order_id: args.orderId, status: 'ok' }; }
      if (command === 'delete_order') { orders = orders.filter(o => o.id !== args.orderId); return null; }
      return invoke(command, args);
    };
    const listenIn = (value: any) => {
      value.event = { ...value.event, listen: async (name: string, fn: (event: unknown) => void) => {
        const heard = listeners.get(name) ?? new Set(); heard.add(fn); listeners.set(name, heard);
        return () => heard.delete(fn);
      } };
    };
    const over = (key: string, install: (value: any) => void) => {
      let held: unknown;
      Object.defineProperty(window, key, { configurable: true, get: () => held, set: (value) => { install(value); held = value; } });
    };
    over('__TAURI_INTERNALS__', (value) => { if (value?.invoke) value.invoke = wrap(value.invoke); });
    over('__TAURI__', (value) => { if (value?.core?.invoke) value.core = { ...value.core, invoke: wrap(value.core.invoke) }; listenIn(value); });
  });
}

const cell = (page: Page, label: string) => page.locator('.view-pane:not([hidden]) .ui-totals > *', { hasText: label });
const open = (page: Page, view: RegExp) => page.locator('.sidebar').getByRole('button', { name: view }).click();

test('Sell counts the listings before My orders is opened', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=orders-unowned');
  await expect(cell(page, 'Needs fixing')).toContainText('1');
  await expect(page.locator('.sidebar').getByRole('button', { name: /^My orders/ }).locator('.badge')).toHaveText('1');
  await open(page, /^My orders/);
  await expect(page.getByRole('region', { name: 'My WFM listings' }).getByText('1 not owned')).toBeVisible();
  await expect(cell(page, 'Needs fixing')).toContainText('1');
});

/** Lists the Primed Flow pick and closes the review; its row says so. */
async function listPick(page: Page, before?: () => Promise<unknown>) {
  await page.goto('/?preview-desktop&sample');
  const pick = page.getByRole('button', { name: 'List Primed Flow on WFM' });
  await expect(pick).toBeVisible();
  await before?.();
  await pick.click();
  const review = page.getByRole('dialog');
  // Copies stay free: a pick with none left leaves Top picks, receipt and all.
  await review.getByRole('spinbutton', { name: /^Quantity/ }).fill('2');
  const send = review.getByRole('button', { name: /^Send \d+ listings?$/ });
  await expect(send).toBeEnabled();
  const { protection_state } = await readsOf(page);
  await send.click();
  await expect(review.locator('p.lead').first()).toContainText(/created|updated/);
  // The send is read back at once, with the review still open.
  await expect.poll(async () => (await readsOf(page)).protection_state).toBeGreaterThan(protection_state);
  await page.keyboard.press('Escape');
  const receipt = page.locator('.rs.receipt');
  await expect(receipt).toBeVisible();
  await expect(pick).toHaveCount(0);
  return { pick, receipt };
}
const soldElsewhere = { id: 1, trade: { partner: 'x', kind: 'sale', plat: 30, items: [], log_stamp: null }, adjusted: [], closed: [] };
const native = (page: Page, name: string, payload?: unknown) => page.evaluate(([event, value]) => (window as any).nativeEvent(event, value), [name, payload] as const);
const readsOf = (page: Page) => page.evaluate(() => ({ ...(window as any).asked }));

// Sell is where the player acts on a listing, so it learns of a change made
// anywhere else by itself.
test('Sell follows a listing changed or taken down outside the app, without My orders', async ({ page }) => {
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page);
  const before = (await readsOf(page)).fetch_orders;

  await page.evaluate(() => (window as any).website.edit('primed_flow', { platinum: 81, visible: true, per_trade: null }));
  await native(page, 'inventory-changed');
  await expect(receipt).toContainText('81p');
  await expect(receipt.getByRole('button', { name: /Make visible/ })).toHaveCount(0);

  await page.evaluate(() => (window as any).website.remove('primed_flow'));
  await native(page, 'trade-detected', soldElsewhere);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
  // The holdings read carried the orders: no request of their own.
  expect((await readsOf(page)).fetch_orders).toBe(before);
});

test('Sell reads the orders back after a sale even when the first read fails', async ({ page }) => {
  await page.clock.install();
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page);
  await page.evaluate(() => { (window as any).website.remove('primed_flow'); (window as any).asked.failing = true; });
  await native(page, 'trade-detected', soldElsewhere);
  await page.clock.runFor(1_000);
  await expect(receipt).toBeVisible();
  await page.evaluate(() => { (window as any).asked.failing = false; });
  await page.clock.runFor(3 * 60_000);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
});

test('a listing the market does not show yet stays listed for a minute, not longer', async ({ page }) => {
  await page.clock.install();
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page, () => page.evaluate(() => { (window as any).website.remove('primed_flow'); (window as any).asked.unseen = true; }));
  await page.clock.runFor(20_000);
  await expect(receipt).toBeVisible();
  await expect(pick).toHaveCount(0);
  await page.clock.runFor(60_000);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
});

test('a listing edited or deleted in My orders changes its receipt in Sell', async ({ page }) => {
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page);

  await open(page, /^My orders/);
  const row = page.locator('.orders-table tr', { hasText: 'Primed Flow' });
  await row.locator('button.edit').click();
  await row.locator('.price-input').fill('77');
  await page.keyboard.press('Enter');
  await expect(row.locator('.price-input')).toHaveCount(0);
  await open(page, /^Sell/);
  await expect(receipt).toContainText('77p');

  await open(page, /^My orders/);
  await row.getByRole('button', { name: /^Delete/ }).click();
  await row.getByRole('button', { name: 'Confirm' }).click();
  await expect(row).toHaveCount(0);
  await open(page, /^Sell/);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
});

/** What Own says is listed of Primed Flow, wherever Sell shows the row. */
const ownListed = (page: Page) => page.locator('.view-pane:not([hidden]) tr', { hasText: 'Primed Flow' }).locator('.quantity-note.listed');

test('Sell counts what a resumed batch listed, without My orders', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample=batch-pending');
  await expect(page.getByRole('button', { name: 'List Primed Flow on WFM' })).toBeVisible();
  await page.evaluate(() => (window as any).website.remove('primed_flow'));
  await native(page, 'inventory-changed');
  await expect(ownListed(page)).toHaveCount(0);
  const before = await readsOf(page);
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect(ownListed(page).first()).toHaveText(/^\D*2\D*$/);
  const after = await readsOf(page);
  expect([after.fetch_orders - before.fetch_orders, after.protection_state - before.protection_state]).toEqual([0, 1]);
});

test('signing out takes the account\'s listings off Sell', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow on WFM' })).toBeVisible();
  await page.evaluate(() => (window as any).website.remove('primed_flow'));
  await page.evaluate(() => (window as any).website.add('primed_flow', 1));
  await native(page, 'inventory-changed');
  await expect(ownListed(page).first()).toHaveText(/^\D*1\D*$/);
  await open(page, /^Settings/);
  const before = await readsOf(page);
  await page.getByRole('button', { name: 'Sign out', exact: true }).click();
  await page.getByRole('button', { name: 'Sign out now', exact: true }).click();
  // Signed out, Sell shows estimates and is called Opportunities.
  await open(page, /^Opportunities/);
  await expect(page.locator('.view-pane:not([hidden]) tr', { hasText: 'Primed Flow' }).last()).toBeVisible();
  await expect(ownListed(page)).toHaveCount(0);
  const after = await readsOf(page);
  expect([after.fetch_orders - before.fetch_orders, after.protection_state - before.protection_state]).toEqual([0, 1]);
});

for (const view of ['Sell', 'My orders']) test(`unlocking with ${view} open reads the orders once`, async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample=locked');
  const strip = page.locator('.statusbar');
  await expect(strip.getByRole('button', { name: 'Unlock' })).toBeVisible();
  // My orders asks for the saved sign-in by itself.
  if (view === 'My orders') await open(page, /^My orders/);
  else await strip.getByRole('button', { name: 'Unlock' }).click();
  await expect(strip).toContainText('live');
  await page.waitForTimeout(500);
  expect(await readsOf(page)).toMatchObject({ answered: { fetch_orders: 0, protection_state: 1 } });
});
