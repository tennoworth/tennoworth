import { afterEach, expect, it } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import DemandCell from './DemandCell.svelte';
import type { DemandRead } from '../../contracts/generated/domain';

afterEach(cleanup);

const usage = { name: 'Volnus Prime', category: 'Melee', year: 2025, share: 0.13, peak_mr: 10, by_mr: [1] };
const cell = (liquidity: DemandRead['liquidity']) => {
  const { container } = render(DemandCell, { demand: { usage, inherited: false, liquidity, band: null } });
  return { word: container.querySelector('.liq')!.textContent, title: container.querySelector('.demand')!.getAttribute('title')! };
};

// Volnus Prime was out all year and still sells dozens: little played is not
// slow to sell.
it('says few players use an item, not that it is slow, when it sells', () => {
  const { word, title } = cell('few-players');
  expect(word).toBe('niche');
  expect(title).toMatch(/few players used it in 2025/);
  expect(title).not.toMatch(/slow|rarely/);
});

it('gives no usage word for a prime that came out during the usage year, and says why', () => {
  const { word, title } = cell('part-year');
  expect(word).toBe('-');
  expect(title).toMatch(/out for only part of 2025/);
  expect(title).not.toMatch(/few players/);
});

it('says slow only for an item that is slow to sell', () => {
  const { word, title } = cell('slow-to-sell');
  expect(word).toBe('slow');
  expect(title).toMatch(/slow to sell: under 5 sales in 48 hours/);
});
