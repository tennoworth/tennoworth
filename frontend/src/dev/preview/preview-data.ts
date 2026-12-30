import { NOTIFICATION_CATEGORIES } from '../../contracts/desktop';
import type { AnnouncementFeed } from '../../contracts/generated/desktop';
import type { DomainRequest, UsedBy } from '../../contracts/generated/domain';
import baroNotice from '../../../../tests/fixtures/notifications/baro.json';
import digestNotice from '../../../../tests/fixtures/notifications/digest.json';
import type { NotificationEntry } from '../../contracts/desktop';
import type { OwnedRiven } from '../../domain/rivens';
import { serializeSnapshot } from '../../domain/snapshot';
import { previewOrderVerdicts, previewProtection, type Evaluate } from './protection-preview';
import type { ProtectionInventory, ProtectionPlan } from '../../contracts/protection';
import type { Market } from '../../contracts/data';
import { selectDrifted } from '../../domain/order-drift';

// This module is dynamically imported only by the development preview.
export function createPreview(scenario: string, announcementFeed: AnnouncementFeed | null = null, largeSlugs: string[] = [], native?: { evaluate: Promise<Evaluate>; market: () => Promise<Market> }) {
  const now = Math.floor(Date.now() / 1000);
  const owned = new Map<string, { count: number; name: string; type: string; slug: string; subtype: string | null; kept_lvl: number | null; leveled: number; rank?: number; in_use?: number; used_by?: UsedBy }>([
    ['pyrana_prime_set', { count: 30, name: 'Pyrana Prime Set', type: 'Secondary', slug: 'pyrana_prime_set', subtype: null, kept_lvl: null, leveled: 0 }],
    ['ivara_prime_neuroptics_blueprint', { count: 4, name: 'Ivara Prime Neuroptics Blueprint', type: 'Warframes', slug: 'ivara_prime_neuroptics_blueprint', subtype: null, kept_lvl: null, leveled: 0 }],
    ['neo_n8_relic', { count: 7, name: 'Neo N8 Relic', type: 'Relics', slug: 'neo_n8_relic', subtype: 'intact', kept_lvl: null, leveled: 0 }],
  ]);
  const sessionSample = scenario === 'session' || scenario.endsWith('-trades') || scenario.startsWith('protection') || scenario === 'session-sets' || scenario.startsWith('buyers');
  if (scenario !== 'session-sets') {
    owned.set('arcane_energize', { count: sessionSample ? 24 : 12, name: 'Arcane Energize', type: 'Arcanes', slug: 'arcane_energize', subtype: null, kept_lvl: null, leveled: 0 });
    owned.set('primed_flow', { count: 6, name: 'Primed Flow', type: 'Mods', slug: 'primed_flow', subtype: null, kept_lvl: null, leveled: 0 });
  }
  // `sell-ranked`: three max-rank copies of an arcane beside its unranked
  // ones, one equipped across many loadouts and one the scan could not
  // place, and a max-rank mod on two loadouts.
  if (scenario === 'sell-ranked') {
    const loadouts = (...names: Array<string | null>) => names.map(name => ({ list: name ? 'Suits' : 'OperatorLoadOuts', name }));
    owned.set('arcane_energize||5', { count: 3, name: 'Arcane Energize', type: 'Arcanes', slug: 'arcane_energize', subtype: null, kept_lvl: null, leveled: 0, rank: 5, in_use: 2,
      used_by: { loadouts: loadouts('Mesa Prime', 'Saryn Prime', 'Wisp Prime', 'Wukong Prime', null), unplaced: 1 } });
    owned.set('primed_flow||10', { count: 2, name: 'Primed Flow', type: 'Mods', slug: 'primed_flow', subtype: null, kept_lvl: null, leveled: 0, rank: 10, in_use: 1,
      used_by: { loadouts: loadouts('Kuva Nukor', 'Saryn Prime'), unplaced: 0 } });
  }
  // `sell-sizes`: one fish in two sizes, each priced by its own tier.
  const sizesSample = scenario === 'sell-sizes';
  /** The market the sample serves: with `sell-sizes`, the fish priced by size. */
  const marketFor = (market: Market): Market => {
    if (!sizesSample) return market;
    const tier = (low: number) => ({ avg: low, low_sell: low, low5_avg: low, low20_avg: low, top_buy: low - 1, vol: 12, ratio: 1, buys: 2, sells: 6, median_now: low, median_90d: low });
    return { ...market, items: { ...market.items, glappid: { ...market.items.glappid!, subtypes: ['small', 'medium', 'large'], by_subtype: { small: tier(2), large: tier(14) } } } };
  };
  if (sizesSample) {
    owned.set('glappid|small', { count: 6, name: 'Glappid', type: 'Fish', slug: 'glappid', subtype: 'small', kept_lvl: null, leveled: 0 });
    owned.set('glappid|large', { count: 2, name: 'Glappid', type: 'Fish', slug: 'glappid', subtype: 'large', kept_lvl: null, leveled: 0 });
  }
  if (scenario === 'orders-pricing') {
    owned.set('arcane_momentum', { count: 2, name: 'Arcane Momentum', type: 'Arcanes', slug: 'arcane_momentum', subtype: null, kept_lvl: null, leveled: 0 });
  }
  // Seed rows must not survive based on their position in the current snapshot.
  if (scenario === 'large') owned.clear();
  // A relic arrives held intact, as a scan reports it, so the large sample
  // carries the relic plan request of a player with many relics.
  largeSlugs.forEach((slug, i) => {
    const name = slug.split('_').map(word => word.charAt(0).toUpperCase() + word.slice(1)).join(' ');
    const relic = slug.endsWith('_relic');
    owned.set(relic ? `${slug}|intact` : slug, { count: 1 + (i % 7), name, type: relic ? 'Relics' : 'Misc', slug, subtype: relic ? 'intact' : null, kept_lvl: null, leveled: 0 });
  });
  if (scenario.startsWith('protection')) {
    owned.set('akbolto_prime_barrel', { count: 5, name: 'Akbolto Prime Barrel', type: 'Misc', slug: 'akbolto_prime_barrel', subtype: null, kept_lvl: null, leveled: 0 });
  }
  // `goal-unresolved`: a saved crafting goal whose set the market data no
  // longer names, so guidance estimates and listing waits for the goal.
  const retiredGoal = 'retired_prime_set';
  // `protection-count-unreadable`: a stored copies count native refuses to
  // read, so neither it nor the saved rules load until it is set again.
  let countUnreadable = scenario === 'protection-count-unreadable';
  // `protection-ranked-unreadable`: the same for the choice to keep ranked copies.
  let rankedUnreadable = scenario === 'protection-ranked-unreadable';
  // `protection-rules-unreadable`: the same for the stored item rules and goal.
  let rulesUnreadable = scenario === 'protection-rules-unreadable';
  // `protection-item-dropped`: a saved rule names an item the market data no
  // longer has.
  let protectionPlan: ProtectionPlan = { reserves: countUnreadable ? { primed_flow: 2 } : scenario === 'protection-item-dropped' ? { primed_flow: 1, retired_prime_barrel: 4 } : {}, goal: scenario === 'goal-unresolved' ? retiredGoal : null };
  const sampleRecipe = { akbolto_prime_barrel: 2, akbolto_prime_blueprint: 1, akbolto_prime_link: 1, akbolto_prime_receiver: 2 };
  // `orders-unowned` lists an Akbolto Prime Set: the scan holds its parts,
  // never the assembled set, and the parts make one.
  if (scenario === 'orders-unowned') {
    for (const [slug, required] of Object.entries(sampleRecipe)) {
      const name = slug.split('_').map(word => word.charAt(0).toUpperCase() + word.slice(1)).join(' ');
      owned.set(slug, { count: required, name, type: 'Misc', slug, subtype: null, kept_lvl: null, leveled: 0 });
    }
  }
  if (scenario === 'session-sets') {
    owned.clear();
    for (const [slug, required] of Object.entries(sampleRecipe)) {
      const name = slug.split('_').map(word => word.charAt(0).toUpperCase() + word.slice(1)).join(' ');
      owned.set(slug, { count: required * 2 + (slug.endsWith('barrel') ? 1 : 0), name, type: 'Misc', slug, subtype: null, kept_lvl: null, leveled: 0 });
    }
    // One Pyrana Prime's worth of parts: a set that sells for more than its
    // parts, beside Akbolto, whose parts sell for more than the set.
    for (const part of ['Barrel', 'Blueprint', 'Receiver']) {
      const slug = `pyrana_prime_${part.toLowerCase()}`;
      owned.set(slug, { count: 1, name: `Pyrana Prime ${part}`, type: 'Secondary', slug, subtype: null, kept_lvl: null, leveled: 0 });
    }
  }
  const sampleRivens: OwnedRiven[] = [{
    path: '/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare',
    compat: '/Lotus/Weapons/Tenno/LongGuns/SapientPrimary/SapientPrimaryWeapon',
    slug: null, weaponName: null, rerolls: 2, lvl: 0, pol: 'AP_ATTACK',
    buffs: [{ tag: 'WeaponCritDamageMod', value: 952698242 }],
    curses: [{ tag: 'WeaponProcTimeMod', value: 472179622 }], veiled: false,
  }, {
    path: '/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare',
    compat: '/Lotus/Weapons/Tenno/LongGuns/SapientPrimary/SapientPrimaryWeapon',
    slug: null, weaponName: null, rerolls: 0, lvl: 8, pol: 'AP_TACTIC',
    buffs: [{ tag: 'WeaponFireDamageMod', value: 812345678 }, { tag: 'WeaponFreezeDamageMod', value: 701234567 }, { tag: 'WeaponDamageAmountMod', value: 902345678 }],
    curses: [{ tag: 'WeaponZoomFovMod', value: 401234567 }], veiled: false,
    raw: JSON.stringify({
      compat: '/Lotus/Weapons/Tenno/LongGuns/SapientPrimary/SapientPrimaryWeapon', lvlReq: 11, pol: 'AP_TACTIC', rerolls: 0, lvl: 8,
      buffs: [{ Tag: 'WeaponFireDamageMod', Value: 812345678 }, { Tag: 'WeaponFreezeDamageMod', Value: 701234567 }, { Tag: 'WeaponDamageAmountMod', Value: 902345678 }],
      curses: [{ Tag: 'WeaponZoomFovMod', Value: 401234567 }],
    }),
  }, {
    // The roll guide's other verdicts: a spliced combination buyers look for,
    // and one a hurting negative keeps short of it.
    path: '/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare',
    compat: '/Lotus/Weapons/Tenno/LongGuns/SapientPrimary/SapientPrimaryWeapon',
    slug: null, weaponName: null, rerolls: 5, lvl: 8, pol: 'AP_ATTACK',
    buffs: [{ tag: 'WeaponCritDamageMod', value: 902345678 }, { tag: 'WeaponFireIterationsMod', value: 812345678 }, { tag: 'WeaponViralDamageMod', value: 701234567 }],
    curses: [{ tag: 'WeaponZoomFovMod', value: 401234567 }], veiled: false,
  }, {
    path: '/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare',
    compat: '/Lotus/Weapons/Tenno/LongGuns/SapientPrimary/SapientPrimaryWeapon',
    slug: null, weaponName: null, rerolls: 1, lvl: 3, pol: 'AP_ATTACK',
    buffs: [{ tag: 'WeaponCritDamageMod', value: 852345678 }, { tag: 'WeaponFireIterationsMod', value: 612345678 }],
    curses: [{ tag: 'WeaponRecoilReductionMod', value: 301234567 }], veiled: false,
  }];
  // Long histories exercise the 100-entry pages of Rivens, Ledger and Notifications.
  const longHistory = scenario === 'long-history';
  const LONG = 250;
  const rivens = longHistory
    ? Array.from({ length: LONG }, (_, i) => ({ ...sampleRivens[i % 2], rerolls: i }))
    : sampleRivens;
  const settings = new Map<string, string>([
    ['last-owned-v2', serializeSnapshot({ invName: 'Sample inventory with a deliberately long name', owned, rivens, nativeSnapshotId: 1 }, Date.now())],
    ['sell-onboarding-dismissed', '1'], ['keep-copies-nudge-dismissed', '1'],
  ]);
  // `protection-nothing-kept`: the warning card, not dismissed yet.
  if (scenario === 'protection-nothing-kept') settings.delete('keep-copies-nudge-dismissed');
  // A language already chosen, so the first-run language picker stays away;
  // `first-language` opens it.
  if (scenario !== 'first-language') settings.set('app-language', 'en');
  // An earlier install, so this launch counts as use rather than a first run.
  if (scenario === 'support-prompt') settings.set('prompts', JSON.stringify({ first_seen: Date.now() - 21 * 86_400_000, launches: 6, prompts: {} }));
  const empty = scenario === 'empty';
  // One listing the sample inventory does not own (so the health check has a
  // real issue to report) beside one composed set it cannot report at all: a
  // scan holds set parts, never the assembled set.
  const unownedSample = scenario === 'orders-unowned';
  // `orders-pricing`: a 5-lowest-asks rule against a whole-platinum ask that
  // only a fractional target would flag, a maxed arcane whose rank-0 snapshot
  // price is a fifth of its own, and a set listed far under the market.
  const pricingSample = scenario === 'orders-pricing';
  if (pricingSample) settings.set('price-rule', JSON.stringify({ basis: 'low5-avg', offset: 0 }));
  if (sessionSample) settings.set('view', 'session');
  let notifications: NotificationEntry[] = empty ? [] : [{ id: 1, category: 'trades', title: 'Sold Pyrana Prime Set for 90p', body: 'Pyrana Prime Set ×1 - with Sample trading partner with a long name · Listing update failed; review My Orders. Your completed trade is saved in the Ledger.', target: 'orders', created_at: Math.floor(Date.now() / 1000), read: false, delivery: 'failed' }];
  if (scenario === 'announcements' && announcementFeed?.messages[0]) {
    const message = announcementFeed.messages[0];
    notifications = [{ id: 2, category: 'announcements', title: message.title, body: message.body, target: 'sell', created_at: now, read: false, delivery: 'sent', content: { kind: 'announcement', source_url: message.source_url, ends_at: message.ends_at } }, ...notifications];
  }
  if (scenario === 'notifications') {
    const yesterday = new Date(now * 1000);
    yesterday.setDate(yesterday.getDate() - 1);
    notifications = [
      { id: 4, category: 'baro', title: "Baro Ki'Teer is here", body: baroNotice.expected_body, target: 'baro', created_at: now, read: false, delivery: 'sent', content: baroNotice.expected_content } as NotificationEntry,
      { id: 3, category: 'digest', title: "Today's sell opportunities", body: 'Estimated market values, not guaranteed sales.', target: 'sell', created_at: now - 300, read: true, delivery: 'inbox_only', content: digestNotice.expected_content } as NotificationEntry,
      ...notifications,
      { id: 2, category: 'calendar', title: 'Saved calendar reminder', body: 'Full saved context from before structured notification details. A deliberately long item identity remains readable in the history.', target: 'routines', created_at: yesterday.getTime() / 1000, read: true, delivery: 'pending' },
    ];
  }
  if (longHistory) {
    notifications = Array.from({ length: LONG }, (_, i) => ({
      ...notifications[0], id: LONG - i, title: `Sample sale ${LONG - i}`, created_at: now - i * 3_600, read: i % 3 !== 0,
    }));
  }
  const noOutcome = { listings: 0, quantity_listed: 0, quantity_sold: 0, within_day: { eligible: 0, sold: 0 }, within_week: { eligible: 0, sold: 0 }, median_hours_to_first_sale: null, price_ratio: null, priced_quantity: 0 };
  let listingOutcomes = {
    enabled: true, window_days: 30,
    session: empty ? noOutcome : { listings: 6, quantity_listed: 14, quantity_sold: 9, within_day: { eligible: 5, sold: 3 }, within_week: { eligible: 4, sold: 4 }, median_hours_to_first_sale: 7.5, price_ratio: 0.96, priced_quantity: 7 },
    manual: empty ? noOutcome : { listings: 3, quantity_listed: 3, quantity_sold: 1, within_day: { eligible: 3, sold: 0 }, within_week: { eligible: 2, sold: 1 }, median_hours_to_first_sale: 61, price_ratio: null, priced_quantity: 0 },
  };
  let notificationPreferences = { popups: true, copy_whisper: false, categories: Object.fromEntries(NOTIFICATION_CATEGORIES.map(k => [k, { enabled: true, native: true, in_game: false }])) };
  // `watch-offer` (and `watch-offer-gone`, whose recheck finds it sold) shows the
  // banner a price-watch hit leaves for the player who switches to the app.
  let watchOffer: Record<string, unknown> | null = scenario.startsWith('watch-offer') ? {
    watch_id: 1, slug: 'pyrana_prime_set', name: 'Pyrana Prime Set', side: 'sell', threshold: 70, price: 65, rank: null, subtype: null,
    player: 'Sample_Seller', whisper: '/w Sample_Seller Hi! I want to buy: "Pyrana Prime Set" for 65 platinum. (warframe.market) - TennoWorth',
    seen_at: now - 120, rechecked_at: null, still_listed: null,
  } : null;
  const responses: Record<string, unknown> = {
    // session-sets owns one Pyrana Prime's worth of parts, all free to sell:
    // the sample's Pyrana listings would leave none.
    fetch_orders: empty || scenario.startsWith('buyers') || scenario === 'session-sets' ? [] : pricingSample ? [
      { id: 'preview-flow', platinum: 25, visible: true, quantity: 1, rank: 0, name: 'Primed Flow', slug: 'primed_flow', item_id: 'primed_flow', side: 'sell' as const, per_trade: null, subtype: null },
      { id: 'preview-momentum', platinum: 21, visible: true, quantity: 1, rank: 5, name: 'Arcane Momentum', slug: 'arcane_momentum', item_id: 'arcane_momentum', side: 'sell' as const, per_trade: null, subtype: null },
      { id: 'preview-pyrana', platinum: 45, visible: true, quantity: 1, name: 'Pyrana Prime Set', slug: 'pyrana_prime_set', item_id: 'pyrana_prime_set', side: 'sell' as const, per_trade: null, subtype: null },
    ] : [
      // Repriced to the snapshot in `orders-listed-since`; see the first fetch.
      { id: 'preview-order', platinum: scenario === 'orders-listed-since' ? 60 : 90, visible: true, quantity: 2, name: 'Pyrana Prime Set', slug: 'pyrana_prime_set', item_id: 'pyrana_prime_set', side: 'sell' as const, per_trade: null, subtype: null },
      ...(sessionSample ? [{ id: 'preview-flow', platinum: 26, visible: true, quantity: 5, rank: 0, name: 'Primed Flow', slug: 'primed_flow', item_id: 'primed_flow', side: 'sell' as const, per_trade: null, subtype: null }] : []),
      // An unranked listing of every copy held, which a keep rule then cuts
      // into: a rank-0 listing gets no such verdict, the scan cannot count it.
      ...(scenario.startsWith('protection') ? [{ id: 'preview-ivara', platinum: 15, visible: true, quantity: 4, name: 'Ivara Prime Neuroptics Blueprint', slug: 'ivara_prime_neuroptics_blueprint', item_id: 'ivara_prime_neuroptics_blueprint', side: 'sell' as const, per_trade: null, subtype: null }] : []),
      ...(sessionSample ? [{ id: 'preview-arcane', platinum: 48, visible: true, quantity: 12, rank: 0, name: 'Arcane Energize', slug: 'arcane_energize', item_id: 'arcane_energize', side: 'sell' as const, per_trade: 6, subtype: null }] : []),
      // A listing made since the scan: nothing measures it until the next one.
      ...(scenario === 'orders-listed-since' ? [{ id: 'preview-ash', platinum: 9, visible: true, quantity: 1, name: 'Ash Prime Blueprint', slug: 'ash_prime_blueprint', item_id: 'ash_prime_blueprint', side: 'sell' as const, per_trade: null, subtype: null }] : []),
      ...(unownedSample ? [
        { id: 'preview-unowned', platinum: 12, visible: true, quantity: 1, name: 'Ash Prime Blueprint', slug: 'ash_prime_blueprint', item_id: 'ash_prime_blueprint', side: 'sell' as const, per_trade: null, subtype: null },
        { id: 'preview-set', platinum: 200, visible: true, quantity: 1, name: 'Akbolto Prime Set', slug: 'akbolto_prime_set', item_id: 'akbolto_prime_set', side: 'sell' as const, per_trade: null, subtype: null },
      ] : []),
    ],
    list_watches: empty ? [] : [{
      id: 1, slug: 'pyrana_prime_set', name: 'Pyrana Prime Set', side: 'sell', threshold: 70,
      rank: 0, subtype: null, created_at: now, last_price: 76, last_checked_at: now, last_fired_at: null,
    }],
    list_trades: empty ? [] : Array.from({ length: longHistory ? LONG : 1 }, (_, i) => ({
      id: (longHistory ? LONG : 1) - i, at: now - i * 3_600, partner: 'Sample trading partner with a long name', kind: 'sale', plat: 90 + i,
      // The game trades a set as its parts; the ledger reads them as the set.
      items: ['Pyrana Prime Barrel', 'Pyrana Prime Blueprint', 'Pyrana Prime Receiver'].map(name => ({ name, qty: 1, direction: 'given' })), log_stamp: null, wfm_closed: true, reading: null,
    })),
    eelog_status: {
      path: '/sample/Warframe/EE.log',
      auto_close: false,
      recording:
        scenario === 'ledger-paused'
          ? { paused: { ledger: { error: 'database is locked' } } }
          : scenario === 'log-unreadable'
            ? { paused: { log: { error: 'the game log could not be read' } } }
            : 'recording',
      // `&game=pt` stands in for a game running in another language.
      game_language: new URLSearchParams(location.search).get('game'),
    },
    // An interrupted batch the SPA has to describe. `batch-pending` is work that
    // was never sent; `batch-uncertain` is work whose outcome the market never
    // confirmed, which Resume checks against current orders before any send.
    get_pending_plan:
      scenario === 'batch-pending' || scenario === 'batch-uncertain' || scenario === 'batch-finished'
        ? {
            plan_id: 'preview-plan',
            started_at: new Date(now * 1000 - 3_600_000).toISOString(),
            items: [
              { slug: 'pyrana_prime_set', platinum: 90, quantity: 1, order_type: 'sell', visible: false, status: 'ok' },
              scenario === 'batch-pending'
                ? { slug: 'primed_flow', platinum: 26, quantity: 2, order_type: 'sell', visible: false, status: 'pending' }
                : { slug: 'primed_flow', platinum: 26, quantity: 2, order_type: 'sell', visible: false, status: scenario === 'batch-finished' ? 'ok' : 'uncertain_mutation' },
            ],
          }
        : null,
    trade_session_state: {
      set_recipes: scenario === 'session-sets' ? { akbolto_prime_set: sampleRecipe, pyrana_prime_set: { pyrana_prime_barrel: 1, pyrana_prime_blueprint: 1, pyrana_prime_receiver: 1 } } : {},
      allowance: { remaining: scenario === 'zero-trades' ? 0 : scenario === 'few-trades' ? 3 : scenario === 'unknown-trades' ? null : 24,
        mastery_rank: scenario === 'unknown-trades' ? null : 24, observed_at: now - 120, utc_day: Math.floor(now / 86400), snapshot_id: 1,
        confidence: scenario === 'estimated-trades' ? 'estimated' : scenario === 'unknown-trades' ? 'unknown' : 'scanned',
        reason: null, monitoring: true },
      bulk_slugs: ['logged-out', 'locked', 'keyring-unavailable'].includes(scenario) ? [] : ['arcane_energize'],
    },
    riven_comps: [{
      id: 'sample-comp', price: 60, buyout_price: 60, starting_price: 60, top_bid: null,
      is_direct_sell: true, owner: 'Sample seller', owner_status: 'online', mod_rank: 0,
      mastery_level: 12, re_rolls: 2, polarity: 'madurai', name: 'Sample riven', platform: 'pc',
      created: '2026-07-01T12:00:00.000+00:00', updated: '2026-09-01T12:00:00.000+00:00',
      attributes: [{ url_name: 'critical_damage', value: 88, positive: true }],
    }, {
      id: 'sample-comp-spliced', price: 450, buyout_price: 450, starting_price: 200, top_bid: 260,
      is_direct_sell: false, owner: 'Spliced listing owner', owner_status: 'ingame', mod_rank: 8,
      mastery_level: 14, re_rolls: 31, polarity: 'naramon', name: 'Sample spliced riven', platform: 'pc',
      created: '2026-10-08T01:00:00.000+00:00', updated: '2026-10-08T02:00:00.000+00:00',
      attributes: [
        { url_name: 'critical_damage', value: 141.2, positive: true },
        { url_name: 'viral', value: 118.4, positive: true },
        { url_name: 'damage_vs_infested', value: 0.72, positive: false },
      ],
    }],
    // `locked`: a saved sign-in not opened yet, which Unlock opens.
    wfm_auth_status: { logged_in: scenario !== 'logged-out', unlocked: scenario !== 'logged-out' && scenario !== 'locked' },
  };
  // Counted as the app counts them: the copies each item's own unranked
  // listing holds, and the rest free. Signed out or locked, the orders are unread.
  Object.assign(responses.trade_session_state as object, ((): { copies: Record<string, unknown>; orders_read: boolean; listings: number | null } => {
    const read = !['logged-out', 'locked', 'keyring-unavailable'].includes(scenario);
    const orders = (responses.fetch_orders as Array<{ quantity: number; platinum: number; slug: string; rank?: number; subtype: string | null; side: string; per_trade: number | null; visible: boolean }>)
      .filter((o) => o.side === 'sell');
    const listedOn = (slug: string) => read ? orders.find((o) => o.slug === slug && !o.rank && !o.subtype) : undefined;
    const copies = (slug: string, count: number) => {
      const order = listedOn(slug);
      return { estimated: count, free: read ? Math.max(0, count - (order?.quantity ?? 0)) : null, listed: read ? order?.quantity ?? 0 : null,
        listed_per_trade: order ? order.per_trade ?? 1 : null, ...(order ? { listed_platinum: order.platinum / (order.per_trade ?? 1) } : {}), holds: read ? count : null, hidden: read && order?.visible === false, cap: count };
    };
    return {
      copies: { ...Object.fromEntries([...owned].map(([slug, row]) => [slug, copies(slug, row.count)])),
        ...(scenario === 'session-sets' ? { akbolto_prime_set: copies('akbolto_prime_set', 2), pyrana_prime_set: copies('pyrana_prime_set', 1) } : {}) },
      orders_read: read, listings: read ? orders.filter((o) => o.visible).length : null,
    };
  })());
  // `orders-listed-since` must show only the unchecked count, so its listings
  // sit at the bundled snapshot's own clearing price: a fixed price drifts into
  // a price issue whenever the snapshot is refreshed.
  let listedSincePriced = scenario !== 'orders-listed-since';
  return async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    if ((command === 'fetch_orders' || command === 'protection_state') && !listedSincePriced && native) {
      listedSincePriced = true;
      const market = await native.market();
      const rows = responses.fetch_orders as Array<{ id: string; slug: string; name: string; platinum: number }>;
      const suggested = new Map(selectDrifted(rows.map(row => ({ id: row.id, slug: row.slug, name: row.name, platinum: row.platinum, type: 'sell', item: market.items[row.slug] })))
        .map(drift => [drift.id, drift.suggested]));
      responses.fetch_orders = rows.map(row => ({ ...row, platinum: suggested.get(row.id) ?? row.platinum }));
    }
    if (command === 'save_protection_plan') {
      if (scenario === 'protection-save-error') throw new Error('Sample protection save failed. Your edits are retained.');
      if (args?.plan) rulesUnreadable = false;
      if (args?.plan) protectionPlan = JSON.parse(JSON.stringify(args.plan)) as ProtectionPlan;
      if (args?.keepCopies != null) { settings.set('reserve-copies', String(args.keepCopies)); countUnreadable = false; }
      if (args?.keepRanked != null) { settings.set('reserve-ranked-copies', String(args.keepRanked)); rankedUnreadable = false; }
      return null;
    }
    if (command === 'wfm_logout') { responses.wfm_auth_status = { logged_in: false, unlocked: false }; return null; }
    if (command === 'unlock_jwt') {
      const status = responses.wfm_auth_status as { logged_in: boolean; unlocked: boolean };
      if (!status.logged_in) throw { code: 'needs_login', message: 'Sign in to warframe.market.' };
      responses.wfm_auth_status = { logged_in: true, unlocked: true };
      return null;
    }
    if (command === 'fetch_orders' && !(responses.wfm_auth_status as { unlocked: boolean }).unlocked) {
      throw { code: (responses.wfm_auth_status as { logged_in: boolean }).logged_in ? 'needs_unlock' : 'needs_login', message: 'Opening your saved warframe.market sign-in.' };
    }
    // The trade samples know bulk status only while warframe.market is unlocked, as the app does.
    if (command === 'trade_session_state' && ['few-trades', 'zero-trades', 'estimated-trades'].includes(scenario)) {
      const unlocked = (responses.wfm_auth_status as { unlocked: boolean }).unlocked;
      return { ...structuredClone(responses.trade_session_state as object), supported_slugs: unlocked ? [...owned.keys(), 'arcane_energize'] : null };
    }
    if (command === 'get_keep_settings') return { plan: rulesUnreadable ? null : structuredClone(protectionPlan), keep_copies: countUnreadable ? null : Number(settings.get('reserve-copies') ?? 0), keep_ranked: rankedUnreadable ? null : settings.get('reserve-ranked-copies') === 'true' };
    if (countUnreadable && ['protection_state', 'get_keep_copies'].includes(command)) throw new Error('The keep-copy setting is invalid. Set how many copies to keep again.');
    if (rankedUnreadable && command === 'protection_state') throw new Error('The setting for keeping ranked mods and arcanes is invalid. Save your keep rules again.');
    if (rulesUnreadable && command === 'protection_state') throw new Error('Protected plan could not be read. Review protection before selling.');
    if (command === 'protection_state' || command === 'order_verdicts') {
      if (!native) throw new Error('The preview has no native holdings.');
      const unknown = scenario === 'protection-error' || !(responses.wfm_auth_status as { unlocked: boolean }).unlocked;
      const orders = (responses.fetch_orders as Array<{ id: string; quantity: number; slug: string; rank?: number; subtype: string | null; side: string }>)
        .filter(row => row.side === 'sell').map(row => ({ id: row.id, slug: row.slug, subtype: row.subtype, rank: row.rank ? row.rank : null, quantity: row.quantity, created_at: null }));
      const [evaluate, market] = await Promise.all([native.evaluate, marketFor(await native.market())]);
      const account = {
        plan: structuredClone(protectionPlan), reserveCopies: Number(settings.get('reserve-copies') ?? 0), keepRanked: settings.get('reserve-ranked-copies') === 'true', snapshotId: empty ? null : 1,
        orders: unknown ? null : orders,
        ordersError: scenario === 'logged-out' ? 'Sign in to warframe.market to account for your current listings.' : 'Current sell orders are unavailable.',
        listedSince: ['preview-ash'],
      };
      const rows = [...owned].map(([key, row]) => ({ key, slug: row.slug, subtype: row.subtype, rank: row.rank ?? null, count: row.count, leveled: row.leveled, in_use: row.in_use ?? 0 }));
      if (command === 'order_verdicts') {
        if (unknown) throw { code: 'needs_login', message: 'Sign in to warframe.market to check your listings.' };
        return previewOrderVerdicts(evaluate, market, account, rows);
      }
      const status = responses.wfm_auth_status as { logged_in: boolean; unlocked: boolean };
      const accountOrders = !status.unlocked ? { status: 'failed', error: { code: status.logged_in ? 'needs_unlock' : 'needs_login', message: account.ordersError, category: null, http_status: null } }
        : ['error', 'protection-error', 'loading'].includes(scenario) ? { status: 'failed', error: { code: 'wfm', message: account.ordersError, category: null, http_status: null } }
        : { status: 'read', orders: structuredClone(responses.fetch_orders), unread: [] };
      return { ...previewProtection(evaluate, market, account, args?.inventory as ProtectionInventory, rows), account: accountOrders };
    }
    // The sample's quantity fixes go through: the verdict is the one on screen.
    if (command === 'apply_quantity_fix') {
      const rows = responses.fetch_orders as Array<{ id: string; quantity: number }>;
      responses.fetch_orders = args?.kind === 'not_owned' ? rows.filter(row => row.id !== args?.orderId)
        : rows.map(row => row.id === args?.orderId ? { ...row, quantity: Number(args?.suggested) } : row);
      return { order_id: args?.orderId, status: 'ok', message: null };
    }
    if (command === 'list_notifications') {
      if (scenario === 'loading') await new Promise(resolve => setTimeout(resolve, 1500));
      if (scenario === 'error') throw new Error('Could not load notifications. Retry when storage is available.');
      return structuredClone(notifications);
    }
    if (command === 'mark_notifications_read') { notifications = notifications.map(n => args?.id == null || n.id === args.id ? { ...n, read: true } : n); return null; }
    if (command === 'clear_notifications') { notifications = []; return null; }
    if (command === 'get_notification_preferences') return structuredClone(notificationPreferences);
    if (command === 'set_notification_preferences') { if (scenario === 'preferences-error') throw new Error('Could not save notification preferences.'); notificationPreferences = JSON.parse(JSON.stringify(args?.preferences)) as typeof notificationPreferences; return structuredClone(notificationPreferences); }
    if (command === 'test_notification') return 'Test sent (preview).';
    if (command === 'latest_watch_offer') return structuredClone(watchOffer);
    if (command === 'dismiss_watch_offer') { watchOffer = null; return null; }
    if (command === 'copy_watch_whisper') { if (!watchOffer) throw new Error('This offer has expired.'); await navigator.clipboard?.writeText(String(watchOffer.whisper)).catch(() => {}); return null; }
    if (command === 'recheck_watch_offer') {
      if (watchOffer && watchOffer.rechecked_at == null) watchOffer = { ...watchOffer, rechecked_at: Math.floor(Date.now() / 1000), still_listed: scenario !== 'watch-offer-gone' };
      return structuredClone(watchOffer);
    }
    if (command === 'delete_watch') {
      responses.list_watches = (responses.list_watches as Array<{ id: number }>).filter(watch => watch.id !== args?.id);
      return structuredClone(responses.list_watches);
    }
    if (command === 'check_watches_now') {
      return (responses.list_watches as Array<{ id: number; slug: string; name: string; side: string; threshold: number; last_price: number | null }>).map(watch => ({
        id: watch.id, slug: watch.slug, name: watch.name, side: watch.side, threshold: watch.threshold, price: watch.last_price,
        satisfied: watch.last_price != null && (watch.side === 'sell' ? watch.last_price <= watch.threshold : watch.last_price >= watch.threshold), fire: false,
      }));
    }
    // The native figures over the sample's trades.
    if (command === 'ledger_summary') {
      if (!native) throw new Error('The preview has no native ledger.');
      if (scenario === 'ledger-totals-error') throw { code: 'internal', message: 'Sample totals failure. Retry when storage is available.' };
      const evaluate = await native.evaluate;
      const input = { trades: responses.list_trades, sets: args?.sets, bounds: args?.bounds, now_secs: Math.floor(Date.now() / 1000) };
      return evaluate({ operation: 'ledger_summary', input } as unknown as DomainRequest);
    }
    if (command === 'set_trade_reading') {
      responses.list_trades = (responses.list_trades as Array<{ id: number }>).map(row => row.id === args?.id ? { ...row, reading: args?.reading ?? null } : row);
      return null;
    }
    if (command === 'listing_outcomes') return structuredClone(listingOutcomes);
    if (command === 'set_auto_close') { (responses.eelog_status as { auto_close: boolean }).auto_close = Boolean(args?.enabled); return null; }
    if (command === 'set_listing_outcomes') { listingOutcomes = { ...listingOutcomes, enabled: Boolean(args?.enabled), session: noOutcome, manual: noOutcome }; return null; }
    if (command === 'get_setting') return settings.get(String(args?.key)) ?? null;
    if (command === 'set_setting') { settings.set(String(args?.key), String(args?.value)); return null; }
    if (command === 'get_keep_copies') return Number(settings.get('reserve-copies') ?? 0);
    if (command in responses) {
      if (scenario === 'loading') await new Promise(resolve => setTimeout(resolve, 1500));
      if (scenario === 'error' && ['fetch_orders', 'list_watches', 'list_trades', 'riven_comps', 'trade_session_state'].includes(command)) {
        throw { code: 'internal', message: 'Sample connection failure. Retry when the service is available.' };
      }
      if (command === 'fetch_orders') return { orders: structuredClone(responses.fetch_orders), unread: [] };
      return structuredClone(responses[command]);
    }
    if (command === 'cached_market' && sizesSample) return JSON.stringify(marketFor(await (await fetch('/market.json')).json()));
    if (command === 'live_top_prices') {
      if (pricingSample) {
        const books: Record<string, number[]> = { primed_flow: [24, 25, 26, 27, 28], arcane_momentum: [20, 22, 24], pyrana_prime_set: [60, 64, 66, 68, 70] };
        return (args?.queries as Array<{ slug: string; rank?: number; subtype?: string }>).map(query => {
          const sells = books[query.slug] ?? [];
          return { ...query, sells, buys: [], low_sell: sells[0] ?? null, top_buy: null };
        });
      }
      if (!scenario.startsWith('buyers')) return [];
      if (scenario === 'buyers-error') throw new Error('Sample buyer lookup failed.');
      return (args?.queries as Array<{ slug: string; rank?: number; subtype?: string }>).map(query => ({
        ...query, buys: [12, 10], sells: [15], low_sell: 15, top_buy: 12,
        buyer_book: {
          observed_at: new Date(Date.now() - (scenario === 'buyers-stale' ? 90_000 : 0)).toISOString(),
          own_orders_excluded: scenario !== 'buyers-locked',
          orders: scenario === 'buyers-empty' ? [] : [
            { id: 'sample-buyer-a', user_id: 'sample-a', name: 'SampleBuyerA', user_slug: 'sample_buyer_a', status: 'ingame', platform: 'pc', crossplay: true, quantity: 2, per_trade: 1, platinum: 12 },
            { id: 'sample-buyer-b', user_id: 'sample-b', name: 'SampleBuyerB', user_slug: 'sample_buyer_b', status: 'online', platform: 'pc', crossplay: true, quantity: 3, per_trade: 1, platinum: 10 },
          ],
        },
      }));
    }
    if (command === 'submit_plan') return { plan_id: 'preview-plan', results: (args?.items as Array<{slug: string}>).map(i => ({
      slug: i.slug, status: 'ok', action: i.slug === 'primed_flow' ? 'updated' : 'created', order_id: `preview-${i.slug}`,
    })) };
    if (command === 'bulk_visibility') return (args?.orderIds as string[]).map(order_id => ({ order_id, status: 'ok' }));
    throw new Error('Unsupported sample action: ' + command);
  };
}
