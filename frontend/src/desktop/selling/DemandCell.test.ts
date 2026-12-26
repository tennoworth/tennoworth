import { afterEach, expect, it } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import DemandCell from './DemandCell.svelte';
import type { DemandRead } from '../../contracts/generated/domain';

afterEach(cleanup);

const usage = { name: 'Gyre Prime', category: 'Warframes', year: 2025, share: 0.11, peak_mr: 10, by_mr: [1] };
const cell = (liquidity: DemandRead['liquidity']) => {
  const { container } = render(DemandCell, { demand: { usage, inherited: false, liquidity, band: null } });
  return { word: container.querySelector('.liq')!.textContent, title: container.querySelector('.demand')!.getAttribute('title')! };
};

// Gyre Prime sells hundreds a day: little played is not slow to sell.
it('says few players use an item, not that it is slow, when it sells', () => {
  const { word, title } = cell('few-players');
  expect(word).toBe('niche');
  expect(title).toMatch(/few players use it/);
  expect(title).not.toMatch(/slow|rarely/);
});

it('says slow only for an item that is slow to sell', () => {
  const { word, title } = cell('slow-to-sell');
  expect(word).toBe('slow');
  expect(title).toMatch(/slow to sell: under 5 sales in 48 hours/);
});
