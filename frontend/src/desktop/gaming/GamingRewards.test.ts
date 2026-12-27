import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, screen, waitFor } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import { installTauri, removeTauri } from '../../dev/testing/test-utils';
import fixture from '../../../../tests/fixtures/relic-ocr/result.json';
import GamingRewards from './GamingRewards.svelte';

afterEach(() => { cleanup(); removeTauri(); });

// A saved price can be days old, so the card says which kind it shows.
it('says whether each reward price is live or cached, and nothing without a price', async () => {
  const slot = (index: number, name: string, cachedPlatinum: number | null, livePlatinum: number | null) =>
    ({ ...fixture.slots[0]!, index, name, cachedPlatinum, livePlatinum });
  installTauri(vi.fn(async () => ({ ...fixture, slots: [slot(0, 'Saved', 38, null), slot(1, 'Fresh', 38, 12), slot(2, 'Unpriced', null, null)] })), undefined);
  render(GamingRewards, { props: { settings: null, status: null, onenable: () => {} } });
  const card = (name: string) => screen.getByText(name).closest('li')!.textContent;
  await waitFor(() => expect(card('Saved')).toContain('cached'));
  expect(card('Fresh')).toContain('live');
  expect(card('Fresh')).not.toContain('cached');
  expect(card('Unpriced')).not.toMatch(/cached|live/);
});
