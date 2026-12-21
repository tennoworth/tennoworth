<script lang="ts">
import type { ListingController, WfmAccessController } from './controller.svelte';
import { interruptedBatch } from '../../domain/listing-plan';
import { shortStamp } from '../../ui/format';
import { t } from '../../i18n/i18n.svelte';
import { focusLater, focusView } from '../../ui/keyboard-actions';
  let { listing, marketAccess, onorders, nameOf }: {
    listing: ListingController;
    marketAccess: WfmAccessController;
    onorders: () => void;
    /** An item's display name from its slug. */
    nameOf: (slug: string) => string;
  } = $props();
// The items still to send or confirm, named so the player knows what the
// batch holds before resuming or discarding it.
const SHOWN = 4;
let waiting = $derived((listing.pendingPlan?.items ?? []).filter(item => item.status !== 'ok'));
let waitingText = $derived(waiting.length ? t('listing.waitingItems', { items: [
  ...waiting.slice(0, SHOWN).map(item => `${nameOf(item.slug)}${item.quantity > 1 ? ` ×${item.quantity}` : ''}`),
  ...(waiting.length > SHOWN ? [t('listing.moreItems', { count: waiting.length - SHOWN })] : []),
].join(', ') }) : '');
// Discarding forgets what the batch was sending, so it is confirmed first.
// Sell and Trade Session each show this banner, so focus is found within
// this one; once the batch is gone its buttons are too, and focus returns
// to the view.
let confirming = $state(false);
let root = $state<HTMLElement>();
const uid = $props.id();
function askDiscard() { confirming = true; focusLater(() => root?.querySelector<HTMLElement>('.discard-confirm .keep')); }
function cancelDiscard() { confirming = false; focusLater(() => root?.querySelector<HTMLElement>('.discard')); }
async function discard() {
  confirming = false;
  await listing.doDiscard();
  if (listing.pendingPlan) focusLater(() => root?.querySelector<HTMLElement>('.discard'));
  else requestAnimationFrame(focusView);
}
let batch = $derived(interruptedBatch(listing.pendingPlan));
let uncertainRemaining = $derived(batch?.uncertain ?? 0);
let resumeOk = $derived(listing.resumeResults.filter(r => r.status === 'ok').length);
// Every kind the batch holds is named: a batch can hold pending and
// unconfirmed work at once, and the banner must not hide either.
let detail = $derived(batch ? `· ${[
  batch.pending > 0 ? t('listing.pending', { count: batch.pending }) : null,
  batch.uncertain > 0 ? t('listing.uncertain', { count: batch.uncertain }) : null,
  batch.done > 0 ? t('listing.alreadyDone', { count: batch.done }) : null,
].filter(Boolean).join(', ')}` : '');
let resumeErr = $derived(listing.resumeResults.filter(r => r.status !== 'ok').length);
</script>

  {#if listing.pendingPlan || listing.resumePhase !== 'idle'}
    <!-- The edge follows the phase: a failure is red, a batch to resume is an
         action, and only listings whose outcome is unknown are a caution. -->
    {const settled = $derived(!['running', 'done', 'error'].includes(listing.resumePhase) && !!listing.pendingPlan)}
    {const interrupted = $derived(settled && !!batch)}
    <section data-shell class="card ui-panel pending-banner"
      class:failed={listing.resumePhase === 'error' || (settled && (!batch || !!listing.durabilityError))}
      class:uncertain={interrupted && !listing.durabilityError && uncertainRemaining > 0}
      class:act={interrupted && !listing.durabilityError && uncertainRemaining === 0}
      bind:this={root}>
      {#if listing.resumePhase === 'running'}
        <div data-shell class="row">
          <div data-shell class="src">
            <span data-shell class="dot aging" aria-hidden="true"></span>
            <strong data-shell>{t('listing.resuming')}</strong>
            <span data-shell class="muted">{t('listing.resumingNote')}</span>
          </div>
        </div>
      {:else if listing.resumePhase === 'done'}
        <div data-shell class="row">
          <div data-shell class="src">
            <span data-shell class="dot fresh" aria-hidden="true"></span>
            <strong data-shell>{t('listing.resumed')}</strong>
            <span data-shell class="muted">
              <span data-shell class="ok-text">{t('listing.resumedListed', { count: resumeOk })}</span>{#if resumeErr > 0}{' · '}<span data-shell class="bad">{t('listing.failed', { count: resumeErr })}</span>{/if}.
              {t('listing.stillHidden')}
            </span>
          </div>
          <div data-shell class="row gap-sm">
            <button data-shell class="ghost" onclick={() => { listing.resumePhase = 'idle'; listing.resumeResults = []; }}>{t('listing.dismiss')}</button>
          </div>
        </div>
      {:else if listing.resumePhase === 'error'}
        <div data-shell class="row">
          <div data-shell class="src">
            <span data-shell class="dot failed" aria-hidden="true"></span>
            <strong data-shell>{t('listing.resumeFailed')}</strong>
            <span data-shell class="muted bad">{listing.resumeError}</span>
          </div>
          <div data-shell class="row gap-sm">
            <button data-shell onclick={() => listing.doResume()} disabled={marketAccess.mutationsBlocked}>{t('listing.retry')}</button>
            <button data-shell class="ghost discard" onclick={askDiscard}>{t('listing.discardPending')}</button>
          </div>
        </div>
      {:else if listing.pendingPlan && batch}
        <div data-shell class="row">
          <div data-shell class="src">
            <span data-shell class="dot aging" aria-hidden="true"></span>
            <strong data-shell>{t('listing.interruptedFrom', { time: shortStamp(listing.pendingPlan.started_at) })}</strong>
            {#if listing.durabilityError}<span data-shell class="bad" role="alert">{listing.durabilityError}</span>{/if}
            <span data-shell class="muted">{detail}</span>
            {#if waitingText}<span data-shell class="waiting">{waitingText}</span>{/if}
            {#if uncertainRemaining > 0}
              <span data-shell class="muted">
                {listing.resumeUnresolved ? t('listing.stillUnknown') : t('listing.mayBeLive')}
              </span>
            {/if}
          </div>
          <div data-shell class="row gap-sm">
            {#if batch.resumable}
              <button data-shell onclick={() => listing.doResume()} disabled={marketAccess.mutationsBlocked}>{t('listing.resume')}</button>
            {/if}
            {#if !batch.resumable || uncertainRemaining > 0}
              <button data-shell onclick={onorders}>{t('listing.reviewOrders')}</button>
            {/if}
            <button data-shell class="ghost discard" onclick={askDiscard}>{t('listing.discard')}</button>
          </div>
        </div>
      {:else if listing.pendingPlan}
        <div data-shell class="row">
          <div data-shell class="src">
            <span data-shell class="dot failed" aria-hidden="true"></span>
            <strong data-shell>{t('listing.completedSaved')}</strong>
            <span data-shell class="muted">{listing.durabilityError ?? t('listing.notCleared')}</span>
          </div>
          <div data-shell class="row gap-sm">
            <button data-shell onclick={() => listing.doResume()}>{t('listing.retrySaving')}</button>
            <button data-shell onclick={onorders}>{t('listing.reviewOrders')}</button>
            <button data-shell class="ghost discard" onclick={askDiscard}>{t('listing.discardRecord')}</button>
          </div>
        </div>
      {/if}
      {#if confirming && listing.pendingPlan}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions (Escape backs out of the confirmation.) -->
        <!-- A plain question: the banner already carries the warning, and the red button marks the loss. -->
        <div data-shell class="ui-toolbar discard-confirm" role="group" aria-labelledby="{uid}-discard-question"
          onkeydown={(event) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); cancelDiscard(); } }}>
          <span id="{uid}-discard-question">{t(batch ? 'listing.discardAsk' : 'listing.discardRecordAsk')}</span>
          <button data-shell class="btn bad" onclick={discard}>{t('listing.discardConfirm')}</button>
          <button data-shell class="btn keep" onclick={cancelDiscard}>{t('listing.keepBatch')}</button>
        </div>
      {/if}
    </section>
  {/if}
