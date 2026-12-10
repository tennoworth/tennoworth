import type { ProtectionInventory, ProtectionState } from '../../contracts/protection';
export function sampleAllocation(owned: number, unavailable: number, globalKeep: number, reserved: number, listed: number | null) {
  const protectedCount = Math.max(globalKeep, unavailable + reserved);
  return { owned, protected: protectedCount, estimated: Math.max(0, owned - protectedCount), listed,
    available: listed == null ? null : Math.max(0, owned - protectedCount - listed) };
}

export function sampleGuidance(native: Omit<ProtectionState, 'conflicts'>, inventory: ProtectionInventory, globalKeep: number, required: Record<string, number>, source = 'memory'): ProtectionState {
  const nativeRows = Object.entries(native.items);
  const verified = source === 'memory' && inventory.snapshot_id != null && inventory.snapshot_id === native.snapshot_id
    && Object.keys(inventory.items).length === nativeRows.length
    && nativeRows.every(([slug, row]) => inventory.items[slug]?.count === row.owned);
  const state = verified ? native : { ...native, snapshot_id: null, items: Object.fromEntries(Object.entries(inventory.items).map(([slug, row]) =>
    [slug, sampleAllocation(row.count, row.leveled, globalKeep, (native.plan.reserves[slug] ?? 0) + (required[slug] ?? 0), null)])) };
  // The preview stands in for the native state, which sets this flag.
  const rows = [...Object.values(state.items), ...Object.values(state.ranked ?? {}).flatMap(Object.values)];
  return { ...state, conflicts: rows.some(row => row.protected + (row.listed ?? 0) > row.owned) };
}
