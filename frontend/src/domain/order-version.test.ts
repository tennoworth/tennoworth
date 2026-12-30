import { expect, it } from 'vitest';
import cases from '../../../tests/fixtures/regular-mod-listing.json';
import { orderVersion } from './order-version';

it.each(cases)('$case', ({ rank, subtype, version }) => {
  expect(orderVersion({ rank, subtype })).toBe(version);
});
