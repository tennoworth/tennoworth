<script lang="ts">
  // The production keep strip and editor over a store that keeps nothing: a
  // rule on an owned item, and one whose item left the market data.
  import ProtectedPlan from '../../desktop/selling/ProtectedPlan.svelte';
  import { ProtectionController } from '../../desktop/selling/protection.svelte';
  import type { Market, OwnedRecord } from '../../contracts/data';
  import type { KeepSettings } from '../../contracts/protection';

  const plan = { reserves: { primed_flow: 2, retired_prime_barrel: 4 }, goal: null };
  let settings = $state.raw<KeepSettings>({ plan, keep_copies: 1, keep_ranked: false });
  const row = (slug: string, name: string): [string, OwnedRecord] => [`${slug}|`, { slug, name, count: 5, type: 'Mod', subtype: null, kept_lvl: null, leveled: 0 }];
  const owned = new Map([row('primed_flow', 'Primed Flow'), row('primed_continuity', 'Primed Continuity')]);
  const market = { items: { primed_flow: {}, primed_continuity: {} } } as unknown as Market;
  const controller = new ProtectionController({
    desktopProtectionState: () => new Promise(() => {}),
    desktopKeepSettings: async () => settings,
    desktopSaveProtectionPlan: async (next, copies, ranked) => { settings = { plan: next ?? settings.plan, keep_copies: copies ?? settings.keep_copies, keep_ranked: ranked ?? settings.keep_ranked }; },
  });
  controller.savedPlan = plan;
</script>

<ProtectedPlan {controller} {owned} {market} onconnect={() => {}} reserveCopies={settings.keep_copies} unavailableCount={0} unavailable={false} onscan={() => {}} />
