import type { OwnedRecord } from '../../contracts/data';
import type { CompleteSet } from '../../contracts/generated/domain';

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
 * Fold set verdicts into the Sell inventory. A set that wins takes its copies
 * from its parts; a set that loses keeps its parts free and is only shown when
 * `showLosers` (the Sets view), with nothing to sell.
 */
export function withSets(
  sets: readonly CompleteSet[],
  owned: ReadonlyMap<string, OwnedRecord>,
  availability: ReadonlyMap<string, number>,
  showLosers: boolean,
): WithSets {
  const out: WithSets = { sets: new Map(), availability: new Map(availability), info: new Map(), inSets: new Map() };
  const partKey = new Map<string, string>();
  for (const [key, rec] of owned) if (!rec.subtype) partKey.set(rec.slug, key);
  for (const set of sets) {
    if (!set.set_wins && !showLosers) continue;
    const keys = set.parts.map((part) => partKey.get(part.slug));
    if (keys.some((key) => key === undefined)) continue;
    const free = set.parts.map((part, i) => Math.floor((out.availability.get(keys[i]!) ?? 0) / part.required));
    const copies = set.set_wins ? Math.max(0, Math.min(set.copies, ...free)) : 0;
    set.parts.forEach((part, i) => {
      if (!copies) return;
      const key = keys[i]!;
      out.availability.set(key, (out.availability.get(key) ?? 0) - copies * part.required);
      out.inSets.set(key, (out.inSets.get(key) ?? 0) + copies * part.required);
    });
    const key = `${set.set_slug}|`;
    const first = owned.get(keys[0]!);
    out.sets.set(key, { slug: set.set_slug, name: setName(set.set_name), count: set.copies, type: first?.type ?? 'Misc', subtype: null, kept_lvl: null, leveled: 0 });
    out.availability.set(key, copies);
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
