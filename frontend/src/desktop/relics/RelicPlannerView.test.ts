import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { CrackAnyway } from './crack-anyway.svelte';
import { RelicOrder } from './relic-order.svelte';
import RelicPlannerView from './RelicPlannerView.svelte';
import { DomainResult } from '../selling/domain-result.svelte';
import type { RelicPlanEntry, RelicVerdict } from '../../contracts/generated/domain';

afterEach(cleanup);

function entry(name: string, owned: number, epp: number, sellNow: number, verdict: RelicVerdict): RelicPlanEntry {
  return {
    relic_slug: name.toLowerCase().replace(/ /g, '_'), relic_name: name, owned, epp, epp_owned: epp * owned,
    stack_value: verdict === 'sell-intact' ? sellNow * owned : epp * owned,
    sell_now: sellNow, moving_count: 6, total_rewards: 6, rewards: [],
    decision: { ladder: [], best: null, sellNow, movingCount: 6, totalRewards: 6, verdict },
  };
}

describe('RelicPlannerView', () => {
  it('values each relic by its own decision, so Sell intact counts the sale', () => {
    const plan = [entry('Meso O2 Relic', 9, 6.3, 15, 'sell-intact'), entry('Meso T7 Relic', 17, 5.3, 0, 'crack')];
    const relicResult = new DomainResult<RelicPlanEntry[]>(() => []);
    relicResult.value = plan;
    relicResult.phase = 'done';
    render(RelicPlannerView, { props: { relicResult, relicPlan: plan, relicSurfaceAge: null, onretry: () => {} } });
    // 9 sold intact at 15p, not 9 cracked at 6.3p; the crack row keeps its EV.
    const rows = screen.getAllByRole('row').slice(1);
    expect(within(rows[0]).getByTitle('Selling all 9 intact at 15p each.').textContent).toMatch(/≈135\s*p/);
    expect(within(rows[1]).getByText(/≈90/)).toBeTruthy();
    expect(within(screen.getByRole('group', { name: 'Relics summary' })).getByText(/≈225/)).toBeTruthy();
  });

  it('keeps the sale of a slow relic out of Expected and beside it, until the player cracks it', async () => {
    const plan = [
      { ...entry('Meso V6 Relic', 4, 10, 50, 'sell-intact'), sell_vol: 1 },
      { ...entry('Axi S2 Relic', 2, 11, 20, 'sell-intact'), sell_vol: 40 },
      { ...entry('Lith V20 Relic', 3, 10, 7, 'crack'), sell_vol: 0 },
    ];
    const relicResult = new DomainResult<RelicPlanEntry[]>(() => []);
    relicResult.value = plan;
    relicResult.phase = 'done';
    const store = { getSetting: () => null, setSetting: async () => {} };
    render(RelicPlannerView, { props: { relicResult, relicPlan: plan, relicSurfaceAge: null, onretry: () => {}, crackAnyway: new CrackAnyway(store as never) } });
    const summary = () => screen.getByRole('group', { name: 'Relics summary' }).textContent!.replace(/\s+/g, ' ');
    expect(summary()).toMatch(/Expected ?≈70 ?p.*If they sell ?\+200 ?p/);
    await fireEvent.click(screen.getByRole('button', { name: /crack Meso V6 Relic anyway/ }));
    expect(summary()).toMatch(/Expected ?≈110 ?p/);
    expect(summary()).not.toMatch(/If they sell/);
  });

  it('counts a refine at its refined value less its traces, and a plain crack when overruled', async () => {
    const radiant = { refinement: 'radiant' as const, ev: 30, traces: 100, gainOverIntact: 20, platPerTrace: 0.2 };
    const refine = entry('Lith R1 Relic', 10, 10, 0, 'refine');
    const plan = [{ ...refine, stack_value: 150, decision: { ...refine.decision!, best: radiant } }];
    const relicResult = new DomainResult<RelicPlanEntry[]>(() => []);
    relicResult.value = plan;
    relicResult.phase = 'done';
    const store = { getSetting: () => null, setSetting: async () => {} };
    render(RelicPlannerView, { props: { relicResult, relicPlan: plan, relicSurfaceAge: null, onretry: () => {}, crackAnyway: new CrackAnyway(store as never) } });
    expect(screen.getByTitle(/less 0.15p for each of the 1,000 traces/).textContent).toMatch(/≈150\s*p/);
    await fireEvent.click(screen.getByRole('button', { name: /crack Lith R1 Relic anyway/ }));
    expect(screen.getByTitle(/cracking every one you own/).textContent).toMatch(/≈100\s*p/);
  });

  it('says the traces decide it when the refined value alone beats the sale', () => {
    const radiant = { refinement: 'radiant' as const, ev: 30, traces: 100, gainOverIntact: 20, platPerTrace: 0.2 };
    const why = (sellNow: number) => {
      const sale = entry('Lith R1 Relic', 10, 10, sellNow, 'sell-intact');
      const plan = [{ ...sale, decision: { ...sale.decision!, best: radiant } }];
      const relicResult = new DomainResult<RelicPlanEntry[]>(() => []);
      relicResult.value = plan;
      relicResult.phase = 'done';
      render(RelicPlannerView, { props: { relicResult, relicPlan: plan, relicSurfaceAge: null, onretry: () => {} } });
      const text = screen.getAllByRole('row')[1].textContent;
      cleanup();
      return text;
    };
    expect(why(20)).toContain('Selling intact brings more than refining to Radiant once its 100 traces are counted at 0.15p each.');
    expect(why(31)).toContain('The relic clears more intact than its contents.');
  });

  // Meso E1 on 29 December: one seller at 300p and no sale in 48 hours.
  it('marks a relic to sell intact as slow to sell when few are sold, and only that advice', async () => {
    const sale = (name: string, sell_vol: number | undefined) => ({ ...entry(name, 1, 6.3, 225, 'sell-intact'), sell_vol });
    const plan = [sale('Meso E1 Relic', 0), sale('Meso O2 Relic', 4), sale('Axi S1 Relic', 5), sale('Neo N1 Relic', undefined), { ...entry('Meso T7 Relic', 17, 5.3, 4, 'crack'), sell_vol: 0 }];
    const relicResult = new DomainResult<RelicPlanEntry[]>(() => []);
    relicResult.value = plan;
    relicResult.phase = 'done';
    const store = { getSetting: () => null, setSetting: async () => {} };
    render(RelicPlannerView, { props: { relicResult, relicPlan: plan, relicSurfaceAge: null, onretry: () => {}, crackAnyway: new CrackAnyway(store as never) } });
    const label = (name: string) => within(screen.getByRole('link', { name }).closest('tr')!).queryByTitle(/Expect to wait for a buyer/);
    expect(label('Meso E1 Relic')?.textContent).toMatch(/^slow to sell/);
    expect(label('Meso E1 Relic')?.title).toBe('No sales in 48 hours. Expect to wait for a buyer, and treat the price as a guess.');
    expect(label('Meso O2 Relic')?.title).toContain('4 sales in 48 hours');
    for (const name of ['Axi S1 Relic', 'Neo N1 Relic', 'Meso T7 Relic']) expect(label(name), name).toBeNull();
    // The advice stays as it is.
    expect(screen.getAllByText('Sell intact')).toHaveLength(4);
    // Cracked anyway, it is not for sale.
    await fireEvent.click(screen.getByRole('button', { name: /crack Meso E1 Relic anyway/ }));
    expect(label('Meso E1 Relic')).toBeNull();
  });

  // Ivara Prime Blueprint on 24 December: 1.5 times a 6.6p median.
  it('prices a drop in whole platinum', () => {
    const reward = { slug: 'ivara', name: 'Ivara Prime Blueprint', rarity: 'uncommon', chance: 11, low_sell: 9.899999999999999, vol_48h: 3 };
    const plan = [{ ...entry('Meso O2 Relic', 9, 6.3, 0, 'crack'), rewards: [reward, { ...reward, slug: 'none', name: 'Unpriced part', low_sell: 0 }] }];
    const relicResult = new DomainResult<RelicPlanEntry[]>(() => []);
    relicResult.value = plan;
    relicResult.phase = 'done';
    render(RelicPlannerView, { props: { relicResult, relicPlan: plan, relicSurfaceAge: null, onretry: () => {} } });
    const drop = (name: string) => screen.getByText(name).closest('li')!.lastElementChild!.textContent;
    expect(drop('Ivara Prime Blueprint')).toBe('10p');
    expect(drop('Unpriced part')).toBe('-p');
  });

  it('shows the winning Or sell price as the advice, never as an error', () => {
    const plan = [entry('Meso O2 Relic', 9, 6.3, 15, 'sell-intact'), entry('Meso T7 Relic', 17, 5.3, 4, 'crack')];
    const relicResult = new DomainResult<RelicPlanEntry[]>(() => []);
    relicResult.value = plan;
    relicResult.phase = 'done';
    render(RelicPlannerView, { props: { relicResult, relicPlan: plan, relicSurfaceAge: null, onretry: () => {} } });
    const [selling, cracking] = screen.getAllByTitle(/When this beats the crack EV, selling wins/);
    expect(selling.classList.contains('ok-text')).toBe(true);
    expect(cracking.classList.contains('ok-text')).toBe(false);
    expect(document.querySelector('.bad-text')).toBeNull();
  });

  it('sorts by the whole stack on request, says so, and remembers it', async () => {
    // Per crack, as the planner sends them.
    const plan = [entry('Meso O2 Relic', 2, 9, 0, 'crack'), entry('Axi A1 Relic', 3, 5.5, 20, 'sell-intact'), entry('Meso T7 Relic', 17, 5, 0, 'crack')];
    const relicResult = new DomainResult<RelicPlanEntry[]>(() => []);
    relicResult.value = plan;
    relicResult.phase = 'done';
    const saved = new Map<string, string>();
    const store = { getSetting: (key: string) => saved.get(key) ?? null, setSetting: async (key: string, value: string) => { saved.set(key, value); } };
    const props = () => ({ relicResult, relicPlan: plan, relicSurfaceAge: null, onretry: () => {}, order: new RelicOrder(store as never), crackAnyway: new CrackAnyway(store as never) });
    const names = () => screen.getAllByRole('row').slice(1).map((row) => within(row).getByRole('link').textContent);
    const view = render(RelicPlannerView, { props: props() });
    expect(names()).toEqual(['Meso O2 Relic', 'Axi A1 Relic', 'Meso T7 Relic']);
    expect(screen.getByText(/Ranked by expected plat per solo crack/)).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Whole stack' }));
    // 17 cracked at 5p, 3 sold intact at 20p, 2 cracked at 9p.
    expect(names()).toEqual(['Meso T7 Relic', 'Axi A1 Relic', 'Meso O2 Relic']);
    expect(screen.getByText(/Ranked by what your whole stack/)).toBeTruthy();
    expect(screen.queryByText(/per solo crack/)).toBeNull();
    expect(screen.getByRole('button', { name: 'Whole stack' }).getAttribute('aria-pressed')).toBe('true');
    // Overruling a decision changes the row's value, not its place under the
    // focused button; the next visit ranks it by the player's own call, 3
    // cracked at 5.5p.
    const overrule = screen.getByRole('button', { name: /crack Axi A1 Relic anyway/ });
    overrule.focus();
    await fireEvent.click(overrule);
    expect(names()).toEqual(['Meso T7 Relic', 'Axi A1 Relic', 'Meso O2 Relic']);
    expect(document.activeElement).toBe(overrule);
    await view.rerender({ shown: false });
    await view.rerender({ shown: true });
    expect(names()).toEqual(['Meso T7 Relic', 'Meso O2 Relic', 'Axi A1 Relic']);
    // Taking the advice again works the same way.
    await fireEvent.click(screen.getByRole('button', { name: /^Follow the advice for Axi A1 Relic/ }));
    expect(names()).toEqual(['Meso T7 Relic', 'Meso O2 Relic', 'Axi A1 Relic']);
    // Pressing the order already in force is asking to rank.
    await fireEvent.click(screen.getByRole('button', { name: 'Whole stack' }));
    expect(names()).toEqual(['Meso T7 Relic', 'Axi A1 Relic', 'Meso O2 Relic']);
    view.unmount();
    render(RelicPlannerView, { props: props() });
    expect(names()[0]).toBe('Meso T7 Relic');
  });

  it("cracks a relic anyway on the player's say-so, counts the crack and remembers it", async () => {
    const plan = [entry('Meso O2 Relic', 9, 6.3, 15, 'sell-intact'), entry('Meso T7 Relic', 17, 5.3, 0, 'crack')];
    const relicResult = new DomainResult<RelicPlanEntry[]>(() => []);
    relicResult.value = plan;
    relicResult.phase = 'done';
    const saved = new Map<string, string>();
    const store = { getSetting: (key: string) => saved.get(key) ?? null, setSetting: async (key: string, value: string) => { saved.set(key, value); } };
    render(RelicPlannerView, { props: { relicResult, relicPlan: plan, relicSurfaceAge: null, onretry: () => {}, crackAnyway: new CrackAnyway(store as never) } });
    const summary = () => within(screen.getByRole('group', { name: 'Relics summary' }));
    expect(summary().getByText(/≈225/)).toBeTruthy();
    // A plain crack verdict has nothing to overrule.
    expect(screen.getAllByRole('button', { name: /anyway/ })).toHaveLength(1);

    const overrule = screen.getByRole('button', { name: /^I.ll crack Meso O2 Relic anyway$/ });
    overrule.focus();
    await fireEvent.click(overrule);
    // The same button now offers the way back, and keeps focus.
    expect(document.activeElement).toBe(overrule);
    expect(overrule.textContent).toBe('Fine, sell intact');
    const row = screen.getAllByRole('row')[1];
    expect(within(row).getByText('Cracking anyway')).toBeTruthy();
    // 9 cracked at 6.3p (≈57) replaces 9 sold at 15p (135): 57 + 90.
    expect(summary().getByText(/≈147/)).toBeTruthy();
    expect(saved.get('relic-crack-anyway')).toBe('["meso_o2_relic"]');

    cleanup();
    render(RelicPlannerView, { props: { relicResult, relicPlan: plan, relicSurfaceAge: null, onretry: () => {}, crackAnyway: new CrackAnyway(store as never) } });
    expect(screen.getByText('Cracking anyway')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /^Follow the advice for Meso O2 Relic/ }));
    expect(summary().getByText(/≈225/)).toBeTruthy();
    expect(saved.get('relic-crack-anyway')).toBe('[]');
  });
});

// The shell holds the view back while the scan or the market is on its way;
// past that, an idle plan (no relics owned, or a market without relic
// rewards) never finishes, so it is the empty state, not a wait.
it('shows the empty state for a plan that has nothing to run on', () => {
  const relicResult = new DomainResult<RelicPlanEntry[]>(() => []);
  render(RelicPlannerView, { props: { relicResult, relicPlan: [], relicSurfaceAge: null, onretry: () => {} } });
  expect(screen.getByText('No relics in your inventory.')).toBeTruthy();
  expect(screen.queryByRole('status')).toBeNull();
});
