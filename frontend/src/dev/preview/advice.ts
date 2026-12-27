import type { Market } from '../../contracts/data';
import type { AdviceAnswer, DomainRequest, DomainResponse } from '../../contracts/generated/domain';

/** The preview's `sell_advice`: the native advisor from WebAssembly, on the
 *  parts of the snapshot it reads. The history is current but holds no series,
 *  so advice reads as it does for items the calendar alone decides. */
export function previewAdvice(evaluate: (request: DomainRequest) => DomainResponse, market: Market, slugs: string[], withHistory: boolean): AdviceAnswer {
  const today = new Date().toISOString().slice(0, 10);
  const { items, calendar, set_to_parts, relic_rewards } = market;
  const response = evaluate({ operation: 'advisor', input: {
    slugs, now_ms: Date.now(),
    market: { items: Object.fromEntries(slugs.filter((slug) => slug in items).map((slug) => [slug, items[slug]])), calendar, set_to_parts, relic_rewards },
    history: withHistory ? { start: today, through: today, items: {} } : null,
  } });
  if (response.operation !== 'advisor') throw new Error('The calculation returned an unexpected response.');
  return response.result;
}
