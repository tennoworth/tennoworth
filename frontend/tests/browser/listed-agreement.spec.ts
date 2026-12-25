import { expect, test, type Page } from '@playwright/test';

/**
 * Sell, the navigation and My orders describe the same listings, so what one
 * changes the others say too, without My orders having to be opened first.
 * The preview's account forgets what is sent to it; here it remembers.
 */
async function rememberOrders(page: Page) {
  await page.addInitScript(() => {
    type Order = Record<string, unknown> & { id: string; slug: string; rank?: number | null; side: string };
    type Invoke = (command: string, args?: any) => Promise<any>;
    let orders: Order[] | null = null;
    let made = 0;
    const wrap = (invoke: Invoke): Invoke => async (command, args) => {
      orders ??= command === 'fetch_orders' || command === 'submit_plan' ? structuredClone(await invoke('fetch_orders')) : null;
      if (!orders) return invoke(command, args);
      if (command === 'fetch_orders') return structuredClone(orders);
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
    const over = (key: string, install: (value: any) => void) => {
      let held: unknown;
      Object.defineProperty(window, key, { configurable: true, get: () => held, set: (value) => { install(value); held = value; } });
    };
    over('__TAURI_INTERNALS__', (value) => { if (value?.invoke) value.invoke = wrap(value.invoke); });
    over('__TAURI__', (value) => { if (value?.core?.invoke) value.core = { ...value.core, invoke: wrap(value.core.invoke) }; });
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

test('a listing edited or deleted in My orders changes its receipt in Sell', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  const pick = page.getByRole('button', { name: 'List Primed Flow on WFM' });
  await pick.click();
  const review = page.getByRole('dialog');
  await review.getByRole('button', { name: /^Send \d+ listings?$/ }).click();
  await expect(review.locator('p.lead').first()).toContainText(/created|updated/);
  await page.keyboard.press('Escape');
  const receipt = page.locator('.rs.receipt');
  await expect(receipt).toBeVisible();
  await expect(pick).toHaveCount(0);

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
