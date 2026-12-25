import type { OwnedRecord } from '../../contracts/data';
import type { CompleteSet } from '../../contracts/generated/domain';
import { call } from '../../domain/native';

/** What a set row adds to the Sell table: the parts it is made of and which
 *  of the two sells better. The verdict is native (`complete_sets`). */
export interface SetRowInfo {
  /** "Barrel ×2, Blueprint, Link, Receiver ×2". */
  parts: string;
  /** One set's worth of parts at their lowest asks, together. */
  partsLowSell: number;
  /** Set ask minus parts; negative when the parts ask more. */
  gap: number;
  setWins: boolean;
  setVol: number;
}

export interface WithSets {
  /** Set records to add to the inventory, keyed as native keys items. */
  sets: Map<string, OwnedRecord>;
  /** The availability map with each set's copies and what they use taken
   *  from their parts, so no copy is offered twice. */
  availability: Map<string, number>;
  info: Map<string, SetRowInfo>;
  /** Copies of each part key a winning set uses. */
  inSets: Map<string, number>;
}

const setName = (name: string) => (/ set$/i.test(name) ? name : `${name} Set`);

/**
 * Fold set verdicts into the Sell inventory. How many copies each set offers
 * is native (`allocate_sets`, which Trade Session counts its sets with too): a set that
 * wins takes its copies from its parts; one that loses keeps its parts free
 * and is only shown when `showLosers` (the Sets view), with nothing to sell.
 * `owned` holds the copies the verdicts were judged on.
 */
export function withSets(
  sets: readonly CompleteSet[],
  owned: ReadonlyMap<string, OwnedRecord>,
  availability: ReadonlyMap<string, number>,
  showLosers: boolean,
): WithSets {
  const out: WithSets = { sets: new Map(), availability: new Map(availability), info: new Map(), inSets: new Map() };
  const partKey = new Map<string, string>();
  for (const [key, rec] of owned) if (!rec.subtype && rec.rank == null) partKey.set(rec.slug, key);
  const allocation = call({ op: 'allocate_sets', input: {
    sets: sets.map((set) => ({ slug: set.set_slug, parts: Object.fromEntries(set.parts.map((part) => [part.slug, part.required])), takes_copies: set.set_wins })),
    parts: [...partKey].map(([slug, key]) => ({ slug, owned: owned.get(key)!.count, available: availability.get(key) ?? 0 })),
  } });
  for (const [slug, left] of Object.entries(allocation.available)) out.availability.set(partKey.get(slug)!, left);
  for (const [slug, used] of Object.entries(allocation.in_sets)) out.inSets.set(partKey.get(slug)!, used);
  const verdicts = new Map(sets.map((set) => [set.set_slug, set]));
  for (const allocated of allocation.sets) {
    const set = verdicts.get(allocated.slug)!;
    if (!allocated.owned || (!set.set_wins && !showLosers)) continue;
    const key = `${set.set_slug}|`;
    const first = owned.get(partKey.get(set.parts[0]!.slug)!);
    out.sets.set(key, { slug: set.set_slug, name: setName(set.set_name), count: allocated.owned, type: first?.type ?? 'Misc', subtype: null, kept_lvl: null, leveled: 0 });
    out.availability.set(key, allocated.copies);
    out.info.set(set.set_slug, {
      parts: set.parts.map((part) => (part.required > 1 ? `${part.name} ×${part.required}` : part.name)).join(', '),
      partsLowSell: set.parts_low_sell,
      gap: set.set_low_sell - set.parts_low_sell,
      setWins: set.set_wins,
      setVol: set.set_vol,
    });
  }
  return out;
}
