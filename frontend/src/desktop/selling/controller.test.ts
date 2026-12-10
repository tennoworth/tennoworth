import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ListingController, WfmAccessController } from './controller.svelte';
import type { AccessStatus } from '../../contracts/generated/desktop';
import type { PendingPlan } from '../../contracts/data';

/** A saved batch with one item still to send. */
const unfinished: PendingPlan = {
  plan_id: 'p',
  started_at: '2026-09-21T10:00:00Z',
  items: [{ slug: 'primed_flow', platinum: 26, quantity: 2, order_type: 'sell', visible: false, status: 'pending' }],
};

function controller(getPendingPlan: () => Promise<PendingPlan | null>) {
  return new ListingController(
    {
      getPendingPlan: vi.fn(getPendingPlan),
      resumePendingPlan: vi.fn(),
      discardPendingPlan: vi.fn(),
      status: vi.fn(),
      logout: vi.fn(),
    },
    () => {},
  );
}

it('reads the saved batch straight through when nothing is in flight', async () => {
  const port = vi.fn().mockResolvedValue(unfinished);
  const c = controller(port);

  await c.refreshPendingPlan();

  expect(port).toHaveBeenCalledTimes(1);
  expect(c.pendingPlan).toEqual(unfinished);
});

/// The defect: the native side writes the plan before the first request and
/// deletes it once the batch completes, so a read during a send captures work
/// in progress. Nothing re-read it afterwards, so closing the review mid-send
/// left a phantom interrupted batch that Resume could only answer with
/// `no_pending`.
it('holds a read made during a send and replays it once the send settles', async () => {
  let settle!: () => void;
  let reads = 0;
  const c = controller(() => {
    reads += 1;
    return Promise.resolve(unfinished);
  });

  const send = c.trackSend(() => new Promise<void>((resolve) => { settle = resolve; }));

  // The review closes while the send is still running. The plan file exists
  // right now and would read as an all-pending interrupted batch, so no read is
  // allowed to happen yet.
  await c.refreshPendingPlan();
  expect(reads, 'an in-flight read must not happen at all').toBe(0);
  expect(c.pendingPlan, 'and must not invent a batch').toBeNull();

  settle!();
  await send;

  expect(reads, 'the settled read happens exactly once').toBe(1);
  expect(c.pendingPlan, 'and shows the batch as it stands after the send').toEqual(unfinished);
});

it('clears a stale batch once a settled read finds nothing left', async () => {
  let settle!: () => void;
  const c = controller(() => Promise.resolve(null));

  const send = c.trackSend(() => new Promise<void>((resolve) => { settle = resolve; }));
  await c.refreshPendingPlan();
  settle!();
  await send;

  expect(c.pendingPlan, 'a completed batch leaves nothing to resume').toBeNull();
});

it('a read after a failed send still shows what was left unfinished', async () => {
  let fail!: () => void;
  const c = controller(() => Promise.resolve(unfinished));

  const send = c.trackSend(() => new Promise<void>((_, reject) => { fail = () => reject(new Error('offline')); }));

  await c.refreshPendingPlan();
  fail!();
  await send.catch(() => {});

  expect(c.pendingPlan, 'the unsent batch is reported').toEqual(unfinished);
});

it('a send that settles without a pending read does not read one', async () => {
  const port = vi.fn().mockResolvedValue(null);
  const c = controller(port);

  await c.trackSend(async () => 'done');

  expect(port, 'no read was asked for, so none happens').not.toHaveBeenCalled();
});

it('a read failure leaves the last known batch alone', async () => {
  const c = controller(() => Promise.reject(new Error('ipc down')));
  c.pendingPlan = unfinished;

  await c.refreshPendingPlan();

  expect(c.pendingPlan, 'a failed read is not an absent batch').toEqual(unfinished);
});

it('reports a pending read failure without losing the saved batch', async () => {
  const c = controller(() => Promise.reject(new Error('journal unreadable')));
  c.pendingPlan = unfinished;
  await c.refreshPendingPlan();
  expect(c.pendingPlan).toEqual(unfinished);
  expect(c.resumePhase).toBe('error');
  expect(c.resumeError).toContain('journal unreadable');
});

it('keeps a failed post-resume journal read visible', async () => {
  const c = controller(() => Promise.reject(new Error('journal unreadable')));
  c.pendingPlan = unfinished;
  await c.doResume();
  expect(c.pendingPlan).toEqual(unfinished);
  expect(c.resumePhase).toBe('error');
  expect(c.resumeError).toContain('journal unreadable');
});

describe('WfmAccessController', () => {
  const status = (cooldown_until_ms: number): AccessStatus => ({
    revision: 1, reason: '', cooldown_until_ms, queue_count: 0, outstanding: 0, requests: 0, throttles: 0,
    cache_hits: 0, cache_misses: 0, queue_rejections: 0, mutations_paused: false,
    restrictions: { spacing_ms: 0, concurrency: 1, contract_spacing_ms: 0, watch_interval_ms: 0, pause_all: false, pause_background: false, pause_contracts: false, pause_mutations: false, pause_websockets: false },
  });
  function harness(initial: AccessStatus) {
    let handler: ((s: AccessStatus) => void) | undefined;
    const access = new WfmAccessController({
      desktopAccessStatus: vi.fn().mockResolvedValue(initial),
      listenForTauriEvent: ((_event: string, h: (s: AccessStatus) => void) => { handler = h; return () => {}; }) as never,
    });
    return { access, push: (s: AccessStatus) => handler?.(s) };
  }
  beforeEach(() => { vi.useFakeTimers(); vi.setSystemTime(1_000_000); });
  afterEach(() => { vi.useRealTimers(); });

  it('keeps no timer running while nothing is cooling down', async () => {
    const { access } = harness(status(0));
    const stop = access.start();
    await vi.waitFor(() => expect(access.status).not.toBeNull());
    expect(access.cooling).toBe(false);
    expect(vi.getTimerCount()).toBe(0);
    stop();
  });

  it('ends a cooldown exactly at its deadline without ticking', () => {
    const { access, push } = harness(status(0));
    const stop = access.start();
    push(status(Date.now() + 5_000));
    expect(access.cooling).toBe(true);
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(4_999);
    expect(access.cooling).toBe(true);
    vi.advanceTimersByTime(1);
    expect(access.cooling).toBe(false);
    expect(vi.getTimerCount()).toBe(0);
    stop();
  });

  // Which restrictions stop a listing change is the governor's rule; the
  // view reads its answer and only adds the cooldown's clock.
  it('blocks listing changes while the governor pauses them or a cooldown runs', () => {
    const { access, push } = harness(status(0));
    const stop = access.start();
    push({ ...status(0), restrictions: { ...status(0).restrictions, pause_mutations: true } });
    expect(access.mutationsBlocked).toBe(false);
    push({ ...status(0), mutations_paused: true });
    expect(access.mutationsBlocked).toBe(true);
    push(status(Date.now() + 5_000));
    expect(access.mutationsBlocked).toBe(true);
    push(status(0));
    expect(access.mutationsBlocked).toBe(false);
    stop();
  });

  it('clears its cooldown timer when stopped', () => {
    const { access, push } = harness(status(0));
    const stop = access.start();
    push(status(Date.now() + 60_000));
    stop();
    expect(vi.getTimerCount()).toBe(0);
  });
});

it('says so when a resume leaves an unconfirmed listing unsettled, until the next attempt', async () => {
  const uncertain: PendingPlan = { ...unfinished, items: [{ ...unfinished.items[0], status: 'uncertain_mutation' }] };
  const resume = vi.fn().mockResolvedValue({ plan_id: 'p', results: [{ slug: 'primed_flow', status: 'uncertain_mutation' }] });
  let saved: PendingPlan | null = uncertain;
  const c = new ListingController(
    { getPendingPlan: vi.fn(() => Promise.resolve(saved)), resumePendingPlan: resume, discardPendingPlan: vi.fn().mockResolvedValue(undefined), status: vi.fn(), logout: vi.fn() },
    () => {},
  );
  c.pendingPlan = uncertain;
  expect(c.resumeUnresolved).toBe(false);

  const epoch = c.sessionEpoch;
  await c.doResume();
  expect(c.resumePhase).toBe('idle');
  expect(c.resumeUnresolved, 'the banner must not look untouched').toBe(true);
  expect(c.sessionEpoch, 'nothing was listed, so nothing reloads').toBe(epoch);

  // A resume that settles the batch clears it.
  resume.mockResolvedValue({ plan_id: 'p', results: [{ slug: 'primed_flow', status: 'ok' }] });
  saved = null;
  await c.doResume();
  expect(c.resumePhase).toBe('done');
  expect(c.resumeUnresolved).toBe(false);
  expect(c.sessionEpoch, 'My Orders reloads once a resume lists something').toBe(epoch + 1);

  c.resumeUnresolved = true;
  await c.doDiscard();
  expect(c.resumeUnresolved).toBe(false);
});
