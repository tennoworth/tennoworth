// Catalog names for the Sell view's item types. A row's type is the catalog
// category its item resolved to (warframestat's vocabulary: Mods, Primary,
// Arch-Gun...), else the inventory category it was read from
// (market_domain::inventory::TRADEABLE_CATEGORIES). Both reach the type
// dropdown, so both are worded here; a category the catalog adds later shows
// its raw name until it gets an entry.

import { TRADEABLE_CATEGORIES } from '../../contracts/generated/web';
import type { MessageKey } from '../../i18n/en';

type InventoryCategory = (typeof TRADEABLE_CATEGORIES)[number];

/** Catalog categories a tradeable item resolves to; `Relics` is assigned
 *  natively, `Weapons` is the weapons endpoint's fallback, `Unknown` is a row
 *  with no category. */
export const CATALOG_CATEGORIES = [
  'Mods', 'Arcanes', 'Relics', 'Warframes', 'Primary', 'Secondary', 'Melee', 'Weapons',
  'Arch-Gun', 'Arch-Melee', 'Archwing', 'Sentinels', 'Pets', 'Fish', 'Resources', 'Misc',
  'Gear', 'Skins', 'Quests', 'Unknown',
] as const;
type CatalogCategory = (typeof CATALOG_CATEGORIES)[number];

const TYPE_LABELS: Record<InventoryCategory | CatalogCategory, MessageKey> = {
  // Read natively as Misc; kept so the section is still named.
  MiscItems: 'sell.type.Misc',
  Recipes: 'sell.type.Recipes',
  RawUpgrades: 'sell.type.RawUpgrades',
  Suits: 'sell.type.Suits',
  LongGuns: 'sell.type.LongGuns',
  Pistols: 'sell.type.Pistols',
  Melee: 'sell.type.Melee',
  SpaceGuns: 'sell.type.SpaceGuns',
  SpaceMelee: 'sell.type.SpaceMelee',
  Sentinels: 'sell.type.Sentinels',
  SentinelWeapons: 'sell.type.SentinelWeapons',
  Mods: 'sell.type.Mods',
  Arcanes: 'sell.type.Arcanes',
  Relics: 'sell.type.Relics',
  Warframes: 'sell.type.Suits',
  Primary: 'sell.type.LongGuns',
  Secondary: 'sell.type.Pistols',
  Weapons: 'sell.type.Weapons',
  'Arch-Gun': 'sell.type.SpaceGuns',
  'Arch-Melee': 'sell.type.SpaceMelee',
  Archwing: 'sell.type.Archwing',
  Pets: 'sell.type.Pets',
  Fish: 'sell.type.Fish',
  Resources: 'sell.type.Resources',
  Misc: 'sell.type.Misc',
  Gear: 'sell.type.Gear',
  Skins: 'sell.type.Skins',
  Quests: 'sell.type.Quests',
  Unknown: 'sell.type.Unknown',
};

/** The catalog key naming item type `type`, or null for a category without one. */
export function typeLabelKey(type: string): MessageKey | null {
  return Object.hasOwn(TYPE_LABELS, type) ? TYPE_LABELS[type as keyof typeof TYPE_LABELS] : null;
}
