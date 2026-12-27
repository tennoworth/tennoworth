import { describe, it, expect, vi, afterEach } from 'vitest';
import { screen, fireEvent, waitFor, cleanup, within } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import RivensPanel from './RivensPanel.svelte';
import { installTauri, removeTauri } from '../../dev/testing/test-utils';
import type { Market } from '../../contracts/data';
import { resolveRivens, type OwnedRiven } from '../../domain/rivens';

afterEach(() => { cleanup(); removeTauri(); });

const market = {
  updated_at: '2026-08-17T00:00:00Z', platform: 'pc', item_count: 1, catalog_count: 1,
  catalog: {}, items: {},
  rivens: {
    weapons: {
      acceltra: {
        name: 'Acceltra', disposition: 0.95, riven_type: 'rifle',
        game_ref: '/Lotus/Weapons/Grineer/LongGuns/GrnAcceltra/GrnAcceltra',
      },
    },
    attributes: [
      { game_ref: 'WeaponCritDamageMod', slug: 'critical_damage', name: 'Critical Damage', unit: 'percent' },
      { game_ref: 'WeaponProcTimeMod', slug: 'status_duration', name: 'Status Duration', unit: 'percent' },
      { game_ref: 'WeaponFireDamageMod', slug: 'heat_damage', name: 'Heat', unit: 'percent' },
      { game_ref: 'WeaponFreezeDamageMod', slug: 'cold_damage', name: 'Cold', unit: 'percent' },
      { game_ref: 'WeaponViralDamageMod', slug: 'viral', name: 'Viral', unit: 'percent' },
    ],
    changes: [
      { slug: 'acceltra', name: 'Acceltra', from: 0.9, to: 0.95, seen_at: '2026-08-01T00:00:00Z' },
    ],
  },
  riven_stats: {
    acceltra: {
      name: 'Acceltra',
      unrolled: { avg: 41.75, median: 35, min: 5, max: 400, stddev: 45.23, pop: 10 },
      rolled: { avg: 266.72, median: 100, min: 5, max: 4600, stddev: 580.64, pop: 3 },
    },
  },
  surface_fetched_at: { riven_stats: '2026-08-17T00:00:00Z' },
} as unknown as Market;

const RAW_RIVENS: OwnedRiven[] = [
  {
    path: '/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare',
    compat: '/Lotus/Weapons/Grineer/LongGuns/GrnAcceltra/GrnAcceltra',
    slug: null, weaponName: null,
    rerolls: 2, lvl: 0, pol: 'AP_ATTACK',
    buffs: [{ tag: 'WeaponCritDamageMod', value: 952698242 }],
    curses: [{ tag: 'WeaponProcTimeMod', value: 472179622 }],
    veiled: false,
    raw: '{"compat":"/Lotus/Weapons/Grineer/LongGuns/GrnAcceltra/GrnAcceltra","buffs":[{"Tag":"WeaponCritDamageMod","Value":952698242}],"curses":[{"Tag":"WeaponProcTimeMod","Value":472179622}],"rerolls":2}',
  },
  {
    path: '/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare',
    compat: '/Lotus/Weapons/Grineer/LongGuns/GrnAcceltra/GrnAcceltra',
    slug: null, weaponName: null,
    rerolls: 0, lvl: 0, pol: 'AP_ATTACK',
    buffs: [{ tag: 'WeaponFireDamageMod', value: 1 }, { tag: 'WeaponFreezeDamageMod', value: 1 }],
    curses: [],
    veiled: false,
  },
  {
    path: '/Lotus/Upgrades/Mods/Randomized/PlayerMeleeWeaponRandomModRare',
    compat: null, slug: null, weaponName: null,
    rerolls: 0, lvl: 0, pol: null,
    buffs: [], curses: [], veiled: true,
  },
];

const AUCTIONS = [
  {
    id: 'a1', price: 35, buyout_price: 35, starting_price: 35, top_bid: null,
    is_direct_sell: true, owner: 'Eleven041110', owner_status: 'offline',
    mod_rank: 0, mastery_level: 12, re_rolls: 0, polarity: 'madurai',
    name: 'arma-purado', platform: 'pc',
    created: '2026-08-01T00:00:00.000+00:00', updated: '2026-08-02T00:00:00.000+00:00',
    attributes: [
      { url_name: 'critical_damage', value: 88, positive: true },
      { url_name: 'status_duration', value: 40, positive: false },
    ],
  },
  {
    id: 'a2', price: 60, buyout_price: 60, starting_price: 20, top_bid: 45,
    is_direct_sell: false, owner: 'Someone', owner_status: 'online',
    mod_rank: 0, mastery_level: 15, re_rolls: 5, polarity: 'vazarin',
    name: null, platform: 'pc', created: null, updated: null,
    attributes: [{ url_name: 'viral', value: 90, positive: true }],
  },
];

function makeInvoke() {
  return vi.fn(async (cmd: string, _args?: Record<string, unknown>) => {
    if (cmd === 'riven_comps') return AUCTIONS;
    throw new Error(`unexpected ${cmd}`);
  });
}

/** Focus after a load moves in an animation frame; two are surely past it. */
const frame = () => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())));

describe('RivensPanel', () => {
  it('renders each riven with weapon, stats, band and disposition move', async () => {
    const invoke = makeInvoke();
    installTauri(invoke, undefined);
    const rivens = resolveRivens(RAW_RIVENS, market);
    render(RivensPanel, { props: { market, rivens } });

    expect(await screen.findAllByText('Acceltra')).toHaveLength(2);
    expect(screen.getAllByText('V')).toHaveLength(2); // AP_ATTACK = Madurai
    // The fingerprint proves stat identity, not the final in-game value. The
    // sign sits in its own gutter, drawn as a true minus.
    const stats = screen.getAllByRole('listitem').map((li) => li.textContent?.replace('−', '-'));
    expect(stats).toContain('+Critical Damage');
    expect(stats).toContain('-Status Duration');
    // DE weekly band: rerolled → rolled tier median 100p. pop is DE's 0-100
    // popularity, never a count of sales.
    expect(screen.getByText('100p')).toBeTruthy();
    expect(screen.getByText(/rolled · popularity 3\/100/)).toBeTruthy();
    expect(screen.queryByText(/sold n=/)).toBeNull();
    // disposition move from the change log, once per Acceltra riven
    expect(screen.getAllByText('▲ 5%')).toHaveLength(2);
    // veiled riven renders without a weapon
    expect(screen.getByText('Veiled')).toBeTruthy();
    expect(screen.getByText('challenge to reveal')).toBeTruthy();
  });

  it('reads a typed offer against the weapon band, and an emptied box as no offer', async () => {
    installTauri(makeInvoke(), undefined);
    render(RivensPanel, { props: { market, rivens: resolveRivens(RAW_RIVENS, market) } });
    // The offer check opens under the riven it belongs to.
    expect(screen.queryByRole('spinbutton')).toBeNull();
    const [open] = await screen.findAllByRole('button', { name: /^Check offer / });
    await fireEvent.click(open!);
    const [offer] = await screen.findAllByRole('spinbutton');
    await fireEvent.input(offer!, { target: { value: '200' } });
    // 200p against the rerolled band: over the 100p median, under the ~267p average.
    expect(await screen.findByText('Between median and average')).toBeTruthy();
    await fireEvent.input(offer!, { target: { value: '' } });
    await waitFor(() => expect(screen.queryByText('Between median and average')).toBeNull());
  });

  it('shows the roll guide verdict with its reasons, and credits the guide', async () => {
    installTauri(makeInvoke(), undefined);
    const sellable: OwnedRiven = {
      ...RAW_RIVENS[0]!, raw: undefined,
      buffs: [{ tag: 'WeaponCritDamageMod', value: 1 }, { tag: 'WeaponViralDamageMod', value: 1 }],
      curses: [],
    };
    render(RivensPanel, { props: { market, rivens: resolveRivens([...RAW_RIVENS, sellable], market) } });
    const verdicts = await screen.findAllByTestId('riven-roll');
    // The veiled riven has nothing to judge.
    expect(verdicts).toHaveLength(3);
    // The sign is joined to its stat so a narrow cell never wraps between them.
    const joiner = String.fromCharCode(0x2060);
    expect(verdicts.some((v) => (v.textContent ?? '').includes('-' + joiner + 'Status Duration'))).toBe(true);
    const text = verdicts.map((v) => (v.textContent ?? '').split(joiner).join(''));
    expect(text.filter((v) => v.includes('Weak roll'))).toHaveLength(2);
    expect(text.find((v) => v.includes('-Status Duration'))).toContain('-Status Duration hurts here');
    expect(text.find((v) => v.includes('Sellable'))).toContain('Stats buyers look for on this weapon');
    expect(text.find((v) => v.includes('+Heat'))).toContain('+Heat, +Cold add little here');
    const credit = screen.getByTestId('roll-guide-credit');
    expect(credit.textContent).toContain('44bananas');
    expect(screen.getByRole('link', { name: 'Suggest a change' }).getAttribute('href')).toContain('template=riven-roll.yml');
  });

  it('puts the best verdict first, counts the sellable ones, and filters by verdict', async () => {
    installTauri(makeInvoke(), undefined);
    const sellable: OwnedRiven = {
      ...RAW_RIVENS[0]!, raw: undefined,
      buffs: [{ tag: 'WeaponCritDamageMod', value: 1 }, { tag: 'WeaponViralDamageMod', value: 1 }],
      curses: [],
    };
    // Listed last, so only the verdict order can bring it to the top.
    render(RivensPanel, { props: { market, rivens: resolveRivens([...RAW_RIVENS, sellable], market) } });
    const first = (await screen.findAllByTestId('riven-roll'))[0]!;
    expect(first.textContent).toContain('Sellable');
    const totals = screen.getByRole('group', { name: 'Rivens summary' });
    expect(totals.textContent).toContain('Sellable1');
    const filter = screen.getByTestId('verdict-filter');
    expect(filter.textContent).toContain('Weak 2');
    expect(screen.getByRole('button', { name: 'Almost 0' }).hasAttribute('disabled')).toBe(true);
    await fireEvent.click(screen.getByRole('button', { name: 'Weak 2' }));
    const shown = screen.getAllByTestId('riven-roll').map((v) => v.textContent ?? '');
    expect(shown).toHaveLength(2);
    expect(shown.every((v) => v.includes('Weak roll'))).toBe(true);
    await fireEvent.click(screen.getByRole('button', { name: 'Unrated 1' }));
    expect(screen.queryAllByTestId('riven-roll')).toHaveLength(0);
    expect(screen.getByText('Not judged until unveiled.')).toBeTruthy();
  });

  it('lists the splices a riven qualifies for, and none for one that has no pair', async () => {
    installTauri(makeInvoke(), undefined);
    render(RivensPanel, { props: { market, rivens: resolveRivens(RAW_RIVENS, market) } });
    const options = await screen.findAllByTestId('splice-options');
    expect(options).toHaveLength(1);
    expect(options[0].textContent).toContain('Blast from +Heat and +Cold');
  });

  it('copies the raw riven data for a report, only where it was scanned', async () => {
    installTauri(makeInvoke(), undefined);
    const writeText = vi.fn(async (_text: string) => {});
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    render(RivensPanel, { props: { market, rivens: resolveRivens(RAW_RIVENS, market) } });
    const buttons = await screen.findAllByRole('button', { name: /Copy raw riven data/ });
    expect(buttons).toHaveLength(1);
    await fireEvent.click(buttons[0]);
    await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
    const copied = JSON.parse(writeText.mock.calls[0][0]);
    expect(copied.ItemType).toBe('/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare');
    expect(copied.UpgradeFingerprint.rerolls).toBe(2);
    await screen.findByText('Copied ✓');
  });

  it('warns when a riven carries fingerprint data the app does not read', async () => {
    installTauri(makeInvoke(), undefined);
    const raw = JSON.stringify({ compat: RAW_RIVENS[0].compat, buffs: [], curses: [], advancedTrait: { Tag: 'X', Value: 1 } });
    const rivens = resolveRivens([{ ...RAW_RIVENS[0], raw }, RAW_RIVENS[1]], market);
    render(RivensPanel, { props: { market, rivens } });
    const notes = await screen.findAllByTestId('unread-fingerprint');
    expect(notes).toHaveLength(1);
    expect(notes[0].textContent).toContain('advancedTrait');
  });

  it('shows a disposition decrease as a decrease', async () => {
    installTauri(makeInvoke(), undefined);
    const lowered = {
      ...market,
      rivens: { ...market.rivens, changes: [{ slug: 'acceltra', name: 'Acceltra', from: 1.0, to: 0.95, seen_at: '2026-08-01T00:00:00Z' }] },
    } as unknown as Market;
    render(RivensPanel, { props: { market: lowered, rivens: resolveRivens(RAW_RIVENS, lowered) } });
    expect(await screen.findAllByText('▼ 5%')).toHaveLength(2);
    expect(screen.queryByText(/▲/)).toBeNull();
  });

  it('shows an empty state when nothing is owned', async () => {
    installTauri(makeInvoke(), undefined);
    render(RivensPanel, { props: { market, rivens: [] } });
    await screen.findByText(/No rivens in your scanned inventory/);
  });

  it('fetches and shows comps on demand', async () => {
    const invoke = makeInvoke();
    installTauri(invoke, undefined);
    const rivens = resolveRivens(RAW_RIVENS, market);
    render(RivensPanel, { props: { market, rivens } });

    const compsButton = (await screen.findAllByRole('button', { name: /^Comps / }))[0];
    await fireEvent.click(compsButton);
    // Opens on rolls sharing the riven's positive stats.
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('riven_comps', {
      weapon: 'acceltra', stats: { positive: ['critical_damage'], negative: [] },
    }));
    await screen.findByText('+88.0% Critical Damage');
    expect(screen.getByText('60p')).toBeTruthy();
    expect(screen.getByText(/top bid 45p/)).toBeTruthy();
    expect(screen.getByText('spliced')).toBeTruthy();
    expect(screen.getByText('-40.0% Status Duration')).toBeTruthy();
    expect(screen.getByText('100% stat match')).toBeTruthy();
    expect(screen.getByText('5 rerolls')).toBeTruthy();
    expect(screen.getByText(/Eleven041110/)).toBeTruthy();

    await fireEvent.click(screen.getByRole('button', { name: 'All on weapon' }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('riven_comps', { weapon: 'acceltra', stats: null }));
  });

  it('opens comps under the riven that asked, not every riven on the weapon', async () => {
    installTauri(makeInvoke(), undefined);
    render(RivensPanel, { props: { market, rivens: resolveRivens(RAW_RIVENS, market) } });
    // Two Acceltra rivens plus the veiled one, whose button is disabled.
    const buttons = await screen.findAllByRole('button', { name: /^Comps / });
    expect(buttons).toHaveLength(3);
    await fireEvent.click(buttons[0]);
    await screen.findByText('+88.0% Critical Damage');
    expect(screen.getAllByRole('group', { name: 'Compare with' })).toHaveLength(1);
    expect(screen.getAllByTestId('comps-sample')).toHaveLength(1);
    expect(screen.getAllByRole('button', { name: /^Hide comps / })).toHaveLength(1);
  });

  it('describes the comps sample as a sample, and can ask for a fresh one', async () => {
    const invoke = makeInvoke();
    installTauri(invoke, undefined);
    const rivens = resolveRivens(RAW_RIVENS, market);
    render(RivensPanel, { props: { market, rivens } });

    await fireEvent.click((await screen.findAllByRole('button', { name: /^Comps / }))[0]);
    const sample = await screen.findByTestId('comps-sample');
    expect(sample.textContent).toContain('2 cheapest buyouts');
    expect(sample.textContent).toContain('1 with a spliced trait');
    expect(sample.textContent).toContain('1 dated');
    expect(sample.textContent).toContain('1 online');
    expect(sample.textContent).toContain('1 offline');
    expect(sample.textContent).toContain('listing age is not time-to-sale');
    // The fixture's second auction carries no instant, so its age is unknown
    // rather than zero.
    expect(sample.textContent).not.toContain('no listing dates');

    await fireEvent.click(screen.getByRole('button', { name: 'Refresh sample' }));
    await waitFor(() => expect(
      invoke.mock.calls.filter((call) => call[0] === 'riven_comps').length,
    ).toBe(2));
  });

  it('surfaces a comps fetch failure inline without crashing', async () => {
    const invoke = vi.fn(async (cmd: string) => {
      if (cmd === 'riven_comps') throw new Error('HTTP 503');
      throw new Error(`unexpected ${cmd}`);
    });
    installTauri(invoke, undefined);
    const rivens = resolveRivens(RAW_RIVENS, market);
    render(RivensPanel, { props: { market, rivens } });
    const compsButton = (await screen.findAllByRole('button', { name: /^Comps / }))[0];
    await fireEvent.click(compsButton);
    await screen.findByText(/Couldn.t load comps/);
  });
});

describe('RivensPanel ratings and player prices', () => {
  function sharingInvoke(enabled: boolean, available = true) {
    return vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'get_price_report_preferences') return { enabled, available, sent_this_week: 0 };
      if (cmd === 'get_roll_votes') return [];
      if (cmd === 'send_roll_vote') return [args?.vote];
      if (cmd === 'community_riven_prices') return [
        { weapon: 'acceltra', verdict: 'weak', week: '2026-W47', complete: true, contributors: 5, sales: 6, p25: 20, median: 30, p75: 45 },
        { weapon: 'acceltra', verdict: 'sellable', week: '2026-W47', complete: true, contributors: 7, sales: 9, p25: 220, median: 260, p75: 340 },
      ];
      throw new Error(`unexpected ${cmd}`);
    });
  }

  it('sends a correction built from the riven stats and shows it as the rating for the week', async () => {
    const invoke = sharingInvoke(true);
    installTauri(invoke, undefined);
    render(RivensPanel, { props: { market, rivens: resolveRivens(RAW_RIVENS, market) } });
    const ratings = await screen.findAllByTestId('roll-rating');
    expect(ratings).toHaveLength(2);
    // Player prices for the rows' own verdict, never another verdict's.
    const players = await screen.findAllByTestId('players-price');
    expect(players.map((p) => p.textContent?.replace(/\s+/g, ' ').trim())).toEqual(['Players: 30p · 5 sellers', 'Players: 30p · 5 sellers']);

    const row = ratings.find((r) => r.closest('tr')?.textContent?.includes('Status Duration'))!;
    await fireEvent.click(within(row).getByRole('button', { name: 'No' }));
    await fireEvent.click(within(row).getByRole('combobox'));
    const joiner = String.fromCharCode(0x2060);
    const plain = (el: Element | null) => (el?.textContent ?? '').split(joiner).join('');
    const option = (await screen.findAllByRole('option')).find((o) => plain(o) === '−Status Duration is harmless here')!;
    await fireEvent.click(option);
    await fireEvent.click(within(row).getByRole('button', { name: 'Send' }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('send_roll_vote', {
      vote: { weapon: 'acceltra', verdict: 'weak', agree: false, suggest: { stat: 'status_duration', positive: false, good: true } },
    }));
    // One rating per weapon a week: both Acceltra rows show it.
    await waitFor(() => expect(screen.getAllByText((_, el) => el?.tagName === 'P' && plain(el).startsWith('You said: −Status Duration is harmless here.'))).toHaveLength(2));
  });

  it('asks for price sharing before rating, and hides ratings where sharing is unavailable', async () => {
    const off = sharingInvoke(false);
    installTauri(off, undefined);
    render(RivensPanel, { props: { market, rivens: resolveRivens(RAW_RIVENS, market) } });
    await waitFor(() => expect(off).toHaveBeenCalledWith('get_price_report_preferences'));
    const [first] = await screen.findAllByTestId('roll-rating');
    await fireEvent.click(within(first!).getByRole('button', { name: 'Yes' }));
    expect(within(first!).getByRole('status').textContent).toContain('Turn on price sharing in Settings');
    expect(off).not.toHaveBeenCalledWith('send_roll_vote', expect.anything());
    cleanup();

    installTauri(sharingInvoke(false, false), undefined);
    render(RivensPanel, { props: { market, rivens: resolveRivens(RAW_RIVENS, market) } });
    await screen.findAllByTestId('riven-roll');
    await waitFor(() => expect(screen.queryAllByTestId('players-price')).toHaveLength(2));
    expect(screen.queryAllByTestId('roll-rating')).toHaveLength(0);
  });

  it('shows a rating only under rivens with the verdict it rated', async () => {
    const invoke = sharingInvoke(true);
    installTauri(invoke, undefined);
    const sellable: OwnedRiven = {
      ...RAW_RIVENS[0]!, raw: undefined,
      buffs: [{ tag: 'WeaponCritDamageMod', value: 1 }, { tag: 'WeaponViralDamageMod', value: 1 }],
      curses: [],
    };
    render(RivensPanel, { props: { market, rivens: resolveRivens([...RAW_RIVENS, sellable], market) } });
    const ratings = await screen.findAllByTestId('roll-rating');
    const weak = ratings.find((r) => r.closest('tr')?.textContent?.includes('Status Duration'))!;
    await fireEvent.click(within(weak).getByRole('button', { name: 'Yes' }));
    await waitFor(() => expect(screen.getAllByText('You rated this verdict right this week.')).toHaveLength(2));
    const other = ratings.find((r) => r.closest('tr')?.textContent?.includes('Sellable'))!;
    expect(within(other).getByText('Verdict right?')).toBeTruthy();
  });
});

describe('RivensPanel offer check', () => {
  const NOW = '2026-11-25T12:00:00Z';
  const sellable: OwnedRiven = {
    ...RAW_RIVENS[0]!, raw: undefined,
    buffs: [{ tag: 'WeaponCritDamageMod', value: 1 }, { tag: 'WeaponViralDamageMod', value: 1 }],
    curses: [],
  };
  const PLAYERS = { weapon: 'acceltra', verdict: 'sellable', week: '2026-W47', complete: true, contributors: 7, sales: 9, p25: 220, median: 260, p75: 340 };
  const DE = { ...market, riven_stats: { acceltra: { name: 'Acceltra', rolled: { avg: 210, median: 150, min: 5, max: 980, stddev: 120, pop: 37 } } } } as unknown as Market;

  async function check(riven: OwnedRiven | OwnedRiven[], prices: unknown[] | null, data = DE) {
    vi.useFakeTimers({ toFake: ['Date'], now: new Date(NOW) });
    installTauri(vi.fn(async (cmd: string) => {
      if (cmd === 'community_riven_prices' && prices) return prices;
      throw new Error(`unexpected ${cmd}`);
    }), undefined);
    render(RivensPanel, { props: { market: data, rivens: resolveRivens([riven].flat(), data) } });
    if (prices?.length) await screen.findAllByTestId('players-price');
    await fireEvent.click((await screen.findAllByRole('button', { name: /^Check offer / }))[0]!);
    const box = screen.getByTestId('offer-check');
    const input = within(box).getByRole('spinbutton');
    return { text: () => box.textContent!.replace(/\s+/g, ' '), type: (value: string) => fireEvent.input(input, { target: { value } }) };
  }
  afterEach(() => vi.useRealTimers());

  const answer = () => screen.getByTestId('offer-answer').textContent!.replace(/\s+/g, ' ').trim();

  it('places a sellable roll in DE’s range and says it may sell for more, at any offer', async () => {
    const offer = await check(sellable, null);
    await offer.type('160');
    expect(answer()).toBe('Between median and average. That is its place in DE’s range for every roll of this weapon, which says little about this one. Buyers look for this roll, so it may sell for more. Open Comps to see what similar rivens are listed for before you accept.');
    for (const price of ['2', '100', '149', '300', '2000']) {
      await offer.type(price);
      expect(answer(), `${price}p`).toContain('may sell for more');
    }
  });

  it('shows everything but players’ own line and mark the same, whatever players reported', async () => {
    // Two weapons with the same verdict and one weak roll, so an order taken
    // from reported prices would show.
    const DE2 = { ...DE,
      rivens: { ...market.rivens!, weapons: { ...market.rivens!.weapons, soma: { name: 'Soma', disposition: 0.9, riven_type: 'rifle', game_ref: '/Lotus/Weapons/Tenno/Rifle/Soma' } } },
      riven_stats: { ...DE.riven_stats, soma: { name: 'Soma', rolled: { avg: 90, median: 60, min: 5, max: 500, stddev: 60, pop: 20 } } },
    } as unknown as Market;
    const owned = [sellable, { ...sellable, compat: '/Lotus/Weapons/Tenno/Rifle/Soma' }, RAW_RIVENS[0]!];
    const report = (weapon: string, verdict: string, median: number) => ({ ...PLAYERS, weapon, verdict, p25: median * 0.9, median, p75: median * 1.1 });
    const low = [report('acceltra', 'sellable', 20), report('soma', 'sellable', 4000), report('acceltra', 'weak', 6000)];
    const high = [report('acceltra', 'sellable', 5000), report('soma', 'sellable', 10), report('acceltra', 'weak', 5)];
    // Under ten sellers is a small sample, so both sides of that are covered.
    const many = (prices: typeof low) => prices.map((p) => ({ ...p, contributors: 12 }));
    const reports: Record<string, unknown[]> = { absent: [], low, high, 'low, 12 sellers': many(low), 'high, 12 sellers': many(high) };
    const seen: Record<string, string[]> = {};
    for (const [name, prices] of Object.entries(reports)) {
      const offer = await check(owned, prices, DE2);
      const views: string[] = [];
      const lines = new Set<string | null | undefined>();
      for (const price of ['20', '120', '160', '300', '2000']) {
        await offer.type(price);
        lines.add(screen.queryByTestId('offer-players')?.textContent);
        const view = screen.getByTestId('rivens-view').cloneNode(true) as HTMLElement;
        const own = view.querySelectorAll('[data-testid="players-price"], [data-testid="offer-players"], [data-source="players"]');
        expect(own.length, `${name}: players’ own elements`).toBe(prices.length ? 3 + 1 + 3 : 0);
        own.forEach((el) => el.remove());
        const comments = document.createNodeIterator(view, NodeFilter.SHOW_COMMENT);
        for (let node = comments.nextNode(); node; node = comments.nextNode()) (node as Comment).remove();
        views.push(view.innerHTML.replace(/\s+/g, ' '));
      }
      expect([...lines], `${name}: the players’ line at every offer`).toHaveLength(1);
      seen[name] = views;
      cleanup();
    }
    expect(seen.absent![0]).toContain('offer-answer');
    expect(seen.absent![0]).toContain('Soma');
    for (const [name, views] of Object.entries(seen)) expect(views, name).toEqual(seen.absent);
  });

  it('opens this riven’s Comps from the answer, and keeps them open', async () => {
    const invoke = vi.fn(async (cmd: string) => { if (cmd === 'riven_comps') return AUCTIONS; throw new Error(`unexpected ${cmd}`); });
    installTauri(invoke, undefined);
    render(RivensPanel, { props: { market: DE, rivens: resolveRivens([sellable, RAW_RIVENS[0]!], DE) } });
    await fireEvent.click((await screen.findAllByRole('button', { name: /^Check offer / }))[1]!);
    await fireEvent.input(within(screen.getByTestId('offer-check')).getByRole('spinbutton'), { target: { value: '160' } });
    const comps = within(screen.getByTestId('offer-answer')).getByRole('button', { name: 'Comps' });
    await fireEvent.click(comps);
    await screen.findByTestId('comps-sample');
    // The second riven is the weak one: its single positive stat.
    expect(invoke).toHaveBeenCalledWith('riven_comps', { weapon: 'acceltra', stats: { positive: ['critical_damage'], negative: [] } });
    const drawer = screen.getByTestId('comps-drawer');
    expect(document.activeElement).toBe(drawer);
    await fireEvent.click(comps);
    expect(screen.getByTestId('comps-drawer')).toBe(drawer);
    expect(invoke.mock.calls.filter((call) => call[0] === 'riven_comps')).toHaveLength(1);
  });

  // Focus lands on the comps before warframe.market answers, so what follows
  // has to be said, and the button still leads there meanwhile.
  it('says what the comps are doing, and keeps the answer’s Comps button working while they load', async () => {
    let answer!: (auctions: unknown[]) => void;
    const invoke = vi.fn((cmd: string) => cmd === 'riven_comps' ? new Promise((done) => { answer = done; }) : Promise.reject(new Error(`unexpected ${cmd}`)));
    installTauri(invoke as never, undefined);
    render(RivensPanel, { props: { market: DE, rivens: resolveRivens([sellable, RAW_RIVENS[0]!], DE) } });
    const status = screen.getByTestId('comps-status');
    expect(status.getAttribute('role')).toBe('status');
    expect(status.textContent).toBe('');
    await fireEvent.click((await screen.findAllByRole('button', { name: /^Check offer / }))[1]!);
    await fireEvent.input(within(screen.getByTestId('offer-check')).getByRole('spinbutton'), { target: { value: '160' } });
    const comps = within(screen.getByTestId('offer-answer')).getByRole('button', { name: 'Comps' });
    await fireEvent.click(comps);
    const region = await screen.findByRole('region', { name: 'Comps for Acceltra' });
    expect(document.activeElement).toBe(region);
    expect(status.textContent).toBe('Fetching the cheapest buyouts for Acceltra…');
    comps.focus();
    await fireEvent.click(comps);
    await vi.waitFor(() => expect(document.activeElement).toBe(region));
    expect(comps.getAttribute('aria-disabled')).toBeNull();

    answer(AUCTIONS);
    await waitFor(() => expect(status.textContent).toBe(screen.getByTestId('comps-sample').textContent));
    // The choice pressed keeps the focus while its own fetch runs.
    const all = screen.getByRole('button', { name: 'All on weapon' });
    all.focus();
    await fireEvent.click(all);
    expect((all as HTMLButtonElement).disabled).toBe(false);
    expect(document.activeElement).toBe(all);
    answer([]);
    await waitFor(() => expect(status.textContent).toBe('No buyout auctions for this weapon right now.'));
  });

  it('moves focus to the comps when Try again loads them', async () => {
    let fail = true;
    const invoke = vi.fn(async (_cmd: string) => { if (fail) throw new Error('offline'); return AUCTIONS; });
    installTauri(invoke as never, undefined);
    render(RivensPanel, { props: { market: DE, rivens: resolveRivens([sellable, RAW_RIVENS[0]!], DE) } });
    await fireEvent.click((await screen.findAllByRole('button', { name: /^Comps / }))[1]!);
    const again = await screen.findByRole('button', { name: 'Try again' });
    again.focus();
    await fireEvent.click(again);
    await waitFor(() => expect(invoke.mock.calls.filter(([cmd]) => cmd === 'riven_comps')).toHaveLength(2));
    await waitFor(() => expect(again.textContent).toBe('Try again'));
    await frame();
    expect(document.activeElement).toBe(again);
    fail = false;
    await fireEvent.click(again);
    await screen.findByTestId('comps-sample');
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('region', { name: 'Comps for Acceltra' })));
  });

  it('leaves focus where the player has moved it while Try again loads the comps', async () => {
    let answer: ((auctions: unknown[]) => void) | undefined;
    let asked = 0;
    const invoke = vi.fn((cmd: string) => (cmd !== 'riven_comps' || ++asked === 1 ? Promise.reject(new Error('offline')) : new Promise((done) => { answer = done; })));
    installTauri(invoke as never, undefined);
    render(RivensPanel, { props: { market: DE, rivens: resolveRivens([sellable, RAW_RIVENS[0]!], DE) } });
    await fireEvent.click((await screen.findAllByRole('button', { name: /^Comps / }))[1]!);
    await fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    const elsewhere = screen.getAllByRole('button', { name: /^Check offer / })[0]!;
    elsewhere.focus();
    answer!(AUCTIONS);
    await screen.findByTestId('comps-sample');
    await frame();
    expect(document.activeElement).toBe(elsewhere);
  });

  it('prints players’ prices as a labelled figure with the sellers and the week', async () => {
    const offer = await check(sellable, [PLAYERS]);
    await offer.type('160');
    expect(screen.getByTestId('offer-players').textContent!.replace(/\s+/g, ' ').trim())
      .toBe('7 sellers reported a median of 260p for Sellable rolls in week 2026-W47. Reports are not checked. That is a small sample.');
    cleanup();
    await check(sellable, [{ ...PLAYERS, week: '2026-W40', contributors: 12 }]);
    expect(screen.getByTestId('offer-players').textContent!.replace(/\s+/g, ' ').trim())
      .toBe('12 sellers reported a median of 260p for Sellable rolls in week 2026-W40. Reports are not checked. That is not a recent price.');
  });

  it('never calls an offer fair or good on a weak or unrated roll', async () => {
    const unrated: OwnedRiven = { ...RAW_RIVENS[0]!, raw: undefined, buffs: [{ tag: 'NotARealTag', value: 1 }], curses: [] };
    for (const riven of [RAW_RIVENS[0]!, unrated]) {
      const offer = await check(riven, null);
      await offer.type('160');
      expect(answer()).toBe('Between median and average. That is its place in DE’s range for every roll of this weapon, which says little about this one. Open Comps to see what similar rivens are listed for before you accept.');
      await offer.type('2000');
      expect(answer()).toMatch(/^Over the dearest sale DE recorded\./);
      cleanup();
    }
  });

  it('asks for a price above zero, and says nothing while the box is empty', async () => {
    const offer = await check(sellable, [PLAYERS]);
    expect(offer.text()).not.toContain('Enter an offer above 0p');
    await offer.type('0');
    expect(offer.text()).toContain('Enter an offer above 0p');
    expect(screen.queryByTestId('offer-answer')).toBeNull();
    await offer.type('');
    expect(offer.text()).not.toContain('Enter an offer above 0p');
  });
});
