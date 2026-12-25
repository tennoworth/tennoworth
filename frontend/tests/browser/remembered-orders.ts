import type { Page } from '@playwright/test';

/**
 * Sell, the navigation and My orders describe the same listings, so what one
 * changes the others say too, without My orders having to be opened first.
 * The preview's account forgets what is sent to it; here it remembers, and
 * `website` changes it as another client would.
 */
export async function rememberOrders(page: Page) {
  await page.addInitScript(() => {
    type Order = Record<string, unknown> & { id: string; slug: string; rank?: number | null; side: string };
    type Invoke = (command: string, args?: any) => Promise<any>;
    let orders: Order[] | null = null;
    let made = 0;
    let resumed = false;
    const asked = { fetch_orders: 0, protection_state: 0, failing: false, unseen: false, refuse: [] as string[], timeout: false, verdicts: null as null | 'pending' | 'failed' | Record<string, unknown>, gap: null as string | null, asks: null as Record<string, number> | null, shown: [] as string[], hidden: [] as string[], answered: { fetch_orders: 0, protection_state: 0 } };
    // A listing sent here that reads do not show yet, while `unseen` is set.
    const readBack = () => structuredClone(orders!.filter(o => !asked.unseen || !o.id.startsWith('made-')));
    const listeners = new Map<string, Set<(event: unknown) => void>>();
    Object.assign(window, { asked, website: {
      edit: (slug: string, patch: object) => { for (const o of orders ?? []) if (o.slug === slug) Object.assign(o, patch); },
      add: (slug: string, quantity: number, patch: object = {}) => { orders = [...orders ?? [], { id: `web-${slug}`, item_id: slug, slug, name: 'Primed Flow', side: 'sell', platinum: 26, quantity, per_trade: null, visible: true, rank: null, subtype: null, ...patch }]; },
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
      if (command === 'order_verdicts') {
        // Native answers for every order with a null kind when it has nothing
        // to say, whether the scan is good or vouches for nothing: only
        // `evidence` tells the two apart.
        const every = (said: object) => ({ ...Object.fromEntries(orders!.map(o => [o.id, { kind: null, listed: o.quantity, fits: null, scanned: null, given: 0, unsure: 0, certain: false }])), ...said });
        if (asked.gap) return { evidence: { kind: 'none', gap: asked.gap }, orders: every({}), checked: { count: 0, of: 0 }, watched_until: null };
        if (!asked.verdicts) { const found = await invoke(command, args); return { ...found, orders: every(found.orders) }; }
        if (asked.verdicts === 'pending') return new Promise(() => {});
        if (asked.verdicts === 'failed') throw { code: 'internal', message: 'no verdicts' };
        return { evidence: { kind: 'watched' }, orders: every(asked.verdicts), checked: { count: 0, of: 0 }, watched_until: null };
      }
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
      if (command === 'live_top_prices' && asked.asks) return args.queries.map((q: any) => ({ ...q, low_sell: asked.asks![q.slug] ?? null, top_buy: null, sells: q.slug in asked.asks! ? [asked.asks![q.slug]] : [], buys: [] }));
      if (command === 'resume_pending_plan') {
        resumed = true;
        const open = orders.find(o => o.slug === 'primed_flow' && o.side === 'sell');
        if (open) { open.quantity = 2; return { plan_id: 'preview-plan', results: [{ slug: 'primed_flow', status: 'ok', action: 'updated', order_id: open.id }] }; }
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
      if (command === 'update_order') { if (args.patch.visible != null) asked[args.patch.visible ? 'shown' : 'hidden'].push(args.orderId); Object.assign(orders.find(o => o.id === args.orderId)!, args.patch); if (asked.timeout) throw { code: 'wfm', message: 'timed out' }; return { order_id: args.orderId, status: 'ok' }; }
      if (command === 'bulk_visibility') return args.orderIds.map((id: string) => {
        const order = orders!.find(o => o.id === id);
        if (!order || asked.refuse.includes(order.slug)) return { order_id: id, status: 'error', message: order ? 'too many requests' : 'not found' };
        order.visible = args.visible;
        if (args.visible) asked.shown.push(id);
        return { order_id: id, status: 'ok' };
      });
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
