import { describe, expect, it } from 'vitest';
import { crowdAsk } from './book-depth';

const BOOK = { low5_avg: 59.8, low20_avg: 62.2, sells: 72 };

describe('crowdAsk', () => {
  it('gives the ask to match while the price stands above it', () => {
    expect(crowdAsk(62, null, 59, BOOK)).toBe(59);
    expect(crowdAsk(59, null, 59, BOOK)).toBeNull();
    expect(crowdAsk(50, null, 59, BOOK)).toBeNull();
  });

  it('reads a lot by its total', () => {
    expect(crowdAsk(380, 6, 59, BOOK)).toBe(354);
    expect(crowdAsk(354, 6, 59, BOOK)).toBeNull();
  });

  it('says nothing of a book it does not know', () => {
    expect(crowdAsk(62, null, 59, undefined)).toBeNull();
    expect(crowdAsk(62, null, 59, { low5_avg: 59.8, sells: 72 } as never)).toBeNull();
    expect(crowdAsk(62, null, null, BOOK)).toBeNull();
  });
});
