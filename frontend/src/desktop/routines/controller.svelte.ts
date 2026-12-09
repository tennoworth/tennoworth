import type { SettingsStore } from '../../contracts/state-store';
import type { CalendarEvent } from '../../domain/calendar-events';
import { t } from '../../i18n/i18n.svelte';

export type RoutineCadence = 'daily' | 'weekly' | 'monthly';

export interface RoutineTask {
  id: string;
  title: string;
  detail: string;
}

export interface MonthlyGoal {
  id: string;
  text: string;
}

type ListCadence = Exclude<RoutineCadence, 'monthly'>;

/** The built-ins a fresh checklist starts with, in order. */
export const ROUTINE_TASKS = {
  daily: ['login-tribute', 'foundry-build', 'syndicate-standing', 'steel-path-incursions', 'sortie'],
  weekly: ['maroo-treasure', 'archon-hunt', 'nightwave-acts'],
} as const;

/** Built-ins a player can add but nobody starts with: game modes and vendors
 *  that only matter to part of the player base. */
export const OPTIONAL_TASKS = {
  daily: ['focus-cap', 'nightwave-daily', 'open-world-standing', 'acrithis-daily', 'simaris-synthesis'],
  weekly: [
    'elite-temporal-archimedea', 'elite-deep-archimedea', 'netracells', 'bird-3-shard', 'teshin-honors', 'palladino',
    'icebind', 'calendar-1999', 'kahls-garrison', 'the-circuit', 'descendia',
  ],
} as const;

type RoutineTaskId =
  | (typeof ROUTINE_TASKS)[ListCadence][number]
  | (typeof OPTIONAL_TASKS)[ListCadence][number];
const routineTask = (id: RoutineTaskId): RoutineTask => ({ id, title: t(`routine.task.${id}`), detail: t(`routine.task.${id}.detail`) });

const BUILTINS: Record<ListCadence, ReadonlySet<string>> = {
  daily: new Set<string>([...ROUTINE_TASKS.daily, ...OPTIONAL_TASKS.daily]),
  weekly: new Set<string>([...ROUTINE_TASKS.weekly, ...OPTIONAL_TASKS.weekly]),
};

interface PeriodState {
  id: string;
  completed: string[];
}

// v3 keeps v2's monthly goals as they were and adds the daily/weekly lists: an
// ordered id list per cadence, where an id is either a built-in or a
// `task-N` the player wrote (text in `custom`). A built-in missing from its
// list is one the player removed.
interface PersistedRoutineState {
  version: 3;
  periods: Record<RoutineCadence, PeriodState>;
  monthlyGoals: MonthlyGoal[];
  lists: Record<ListCadence, string[]>;
  custom: Record<string, string>;
  /** Next number for a `goal-N` or `task-N` id; the two share one sequence. */
  nextGoalId: number;
}

export const MAX_GOAL_LENGTH = 120;
export const MAX_GOALS = 8;
export const MAX_TASKS = 20;

const NUMBERED_GOAL_ID = /^goal-(\d+)$/;
const CUSTOM_TASK_ID = /^task-(\d+)$/;

export function routinePeriodId(cadence: RoutineCadence, timestamp: number): string {
  const date = new Date(timestamp);
  if (cadence === 'daily') return date.toISOString().slice(0, 10);
  if (cadence === 'monthly') return date.toISOString().slice(0, 7);
  const day = date.getUTCDay();
  const monday = new Date(Date.UTC(date.getUTCFullYear(), date.getUTCMonth(), date.getUTCDate() - ((day + 6) % 7)));
  return monday.toISOString().slice(0, 10);
}

export function nextRoutinePeriod(cadence: RoutineCadence, timestamp: number): number {
  const date = new Date(timestamp);
  if (cadence === 'monthly') return Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + 1, 1);
  if (cadence === 'daily') return Date.UTC(date.getUTCFullYear(), date.getUTCMonth(), date.getUTCDate() + 1);
  const daysToMonday = ((8 - date.getUTCDay()) % 7) || 7;
  return Date.UTC(date.getUTCFullYear(), date.getUTCMonth(), date.getUTCDate() + daysToMonday);
}

function emptyState(now: number): PersistedRoutineState {
  return {
    version: 3,
    periods: {
      daily: { id: routinePeriodId('daily', now), completed: [] },
      weekly: { id: routinePeriodId('weekly', now), completed: [] },
      monthly: { id: routinePeriodId('monthly', now), completed: [] },
    },
    monthlyGoals: [],
    lists: { daily: [...ROUTINE_TASKS.daily], weekly: [...ROUTINE_TASKS.weekly] },
    custom: {},
    nextGoalId: 1,
  };
}

// Keeps known built-ins and custom ids that still have text, in stored order.
// `highest` covers every task-N the payload named, kept or not, for the same
// reason normalizeGoals tracks goal ids.
function normalizeLists(rawLists: unknown, rawCustom: unknown): { lists: Record<ListCadence, string[]>; custom: Record<string, string>; highest: number } {
  const lists: Record<ListCadence, string[]> = { daily: [], weekly: [] };
  const custom: Record<string, string> = {};
  const source = rawCustom && typeof rawCustom === 'object' ? rawCustom as Record<string, unknown> : {};
  const listed = rawLists && typeof rawLists === 'object' ? rawLists as Record<string, unknown> : {};
  let highest = 0;
  const seen = new Set<string>();
  for (const cadence of ['daily', 'weekly'] as const) {
    const ids = listed[cadence];
    // An empty array is a player's choice; a missing or corrupt one is not.
    if (!Array.isArray(ids)) {
      lists[cadence] = [...ROUTINE_TASKS[cadence]];
      continue;
    }
    for (const id of ids) {
      if (typeof id !== 'string' || seen.has(id) || lists[cadence].length === MAX_TASKS) continue;
      const numbered = CUSTOM_TASK_ID.exec(id);
      if (numbered) {
        highest = Math.max(highest, Number(numbered[1]));
        const text = goalText(source[id]);
        if (!text) continue;
        custom[id] = text;
      } else if (!BUILTINS[cadence].has(id)) continue;
      seen.add(id);
      lists[cadence].push(id);
    }
  }
  return { lists, custom, highest };
}

// Both reorder helpers return null when the move cannot change the order, so
// a no-op writes nothing.
function movedIds(ids: string[], id: string, direction: -1 | 1): string[] | null {
  const index = ids.indexOf(id);
  const target = index + direction;
  if (index === -1 || target < 0 || target >= ids.length) return null;
  const next = ids.filter(entry => entry !== id);
  next.splice(target, 0, id);
  return next;
}

// `beforeId` names the row the item should land in front of; null means the
// end of the list. Building the result first makes "already there" a
// comparison rather than index arithmetic.
function reorderedIds(ids: string[], id: string, beforeId: string | null): string[] | null {
  if (!ids.includes(id) || beforeId === id) return null;
  const next = ids.filter(entry => entry !== id);
  const at = beforeId === null ? next.length : next.indexOf(beforeId);
  if (at === -1) return null;
  next.splice(at, 0, id);
  return next.every((entry, index) => entry === ids[index]) ? null : next;
}

function goalText(value: unknown): string {
  return typeof value === 'string' ? value.trim().slice(0, MAX_GOAL_LENGTH) : '';
}

// Ids the payload mentioned are never handed out again, even when the entry
// that carried them was dropped - a stale nextGoalId would otherwise reuse one
// and silently merge two goals into the same completion row.
function normalizeGoals(raw: unknown, rawNextId: unknown): { goals: MonthlyGoal[]; nextGoalId: number } {
  const goals: MonthlyGoal[] = [];
  const seen = new Set<string>();
  let highest = 0;
  if (Array.isArray(raw)) {
    for (const entry of raw) {
      if (!entry || typeof entry !== 'object') continue;
      const { id, text } = entry as Partial<MonthlyGoal>;
      if (typeof id !== 'string' || !id) continue;
      const numbered = NUMBERED_GOAL_ID.exec(id);
      if (numbered) highest = Math.max(highest, Number(numbered[1]));
      if (seen.has(id) || goals.length === MAX_GOALS) continue;
      const value = goalText(text);
      if (!value) continue;
      seen.add(id);
      goals.push({ id, text: value });
    }
  }
  const candidate = typeof rawNextId === 'number' && Number.isInteger(rawNextId) && rawNextId > 0 ? rawNextId : 0;
  return { goals, nextGoalId: Math.max(highest + 1, candidate, 1) };
}

export function parseRoutineState(raw: string | null, now: number): { state: PersistedRoutineState; repaired: boolean } {
  const fallback = emptyState(now);
  if (!raw) return { state: fallback, repaired: false };
  try {
    const candidate = JSON.parse(raw) as Partial<Omit<PersistedRoutineState, 'version'>> & { version?: unknown };
    if ((candidate.version !== 2 && candidate.version !== 3) || !candidate.periods || !Array.isArray(candidate.monthlyGoals)) {
      return { state: fallback, repaired: true };
    }
    const state = emptyState(now);
    const { goals, nextGoalId } = normalizeGoals(candidate.monthlyGoals, candidate.nextGoalId);
    state.monthlyGoals = goals;
    state.nextGoalId = nextGoalId;
    // A v2 payload predates editable lists, so it keeps the defaults emptyState
    // already holds; the version change alone marks it for one rewrite.
    if (candidate.version === 3) {
      const { lists, custom, highest } = normalizeLists(candidate.lists, candidate.custom);
      state.lists = lists;
      state.custom = custom;
      state.nextGoalId = Math.max(state.nextGoalId, highest + 1);
    }
    const allowed: Record<RoutineCadence, Set<string>> = {
      daily: new Set(state.lists.daily),
      weekly: new Set(state.lists.weekly),
      monthly: new Set(goals.map(goal => goal.id)),
    };
    for (const cadence of ['daily', 'weekly', 'monthly'] as const) {
      const source = candidate.periods[cadence];
      if (!source || source.id !== state.periods[cadence].id || !Array.isArray(source.completed)) continue;
      state.periods[cadence].completed = [...new Set(source.completed.filter((id): id is string => typeof id === 'string' && allowed[cadence].has(id)))];
    }
    return { state, repaired: JSON.stringify(state) !== raw };
  } catch {
    return { state: fallback, repaired: true };
  }
}

export class RoutineController {
  cadence = $state<RoutineCadence>('daily');
  now = $state(Date.now());
  state = $state<PersistedRoutineState>(emptyState(this.now));
  monthlyGoalDraft = $state('');
  saving = $state(false);
  saveError = $state('');
  #store: SettingsStore;
  #pending: string | null = null;
  #drain: Promise<void> | null = null;
  #repairOnStart = false;

  constructor(store: SettingsStore, now = Date.now()) {
    this.#store = store;
    this.now = now;
    const parsed = parseRoutineState(store.getSetting('routine-checklist'), now);
    this.state = parsed.state;
    this.#repairOnStart = parsed.repaired;
  }

  get tasks(): RoutineTask[] {
    if (this.cadence !== 'monthly') return this.state.lists[this.cadence].map(id => this.#task(id));
    return this.state.monthlyGoals.map(goal => ({ id: goal.id, title: goal.text, detail: t('routine.goalDetail') }));
  }

  /** Built-ins for the current daily/weekly list that are not on it. */
  get availableBuiltins(): RoutineTask[] {
    if (this.cadence === 'monthly') return [];
    const listed = new Set(this.state.lists[this.cadence]);
    return [...BUILTINS[this.cadence]].filter(id => !listed.has(id)).map(id => routineTask(id as RoutineTaskId));
  }

  get taskLimitReached(): boolean {
    return this.cadence !== 'monthly' && this.state.lists[this.cadence].length >= MAX_TASKS;
  }

  #task(id: string): RoutineTask {
    const text = this.state.custom[id];
    return text ? { id, title: text, detail: t('routine.customDetail') } : routineTask(id as RoutineTaskId);
  }

  addCustomTask(value: string): Promise<void> {
    const text = goalText(value);
    if (this.cadence === 'monthly' || !text || this.taskLimitReached) return Promise.resolve();
    const id = `task-${this.state.nextGoalId}`;
    this.state.nextGoalId += 1;
    this.state.custom[id] = text;
    this.state.lists[this.cadence].push(id);
    return this.#save();
  }

  addBuiltinTask(id: string): Promise<void> {
    if (this.cadence === 'monthly' || this.taskLimitReached) return Promise.resolve();
    const list = this.state.lists[this.cadence];
    if (!BUILTINS[this.cadence].has(id) || list.includes(id)) return Promise.resolve();
    list.push(id);
    return this.#save();
  }

  /** Removes a daily/weekly item; a removed built-in can be added back. */
  removeTask(id: string): Promise<void> {
    if (this.cadence === 'monthly') return Promise.resolve();
    const list = this.state.lists[this.cadence];
    if (!list.includes(id)) return Promise.resolve();
    this.state.lists[this.cadence] = list.filter(entry => entry !== id);
    delete this.state.custom[id];
    this.#forgetCompletion(this.cadence, id);
    return this.#save();
  }

  moveTask(id: string, direction: -1 | 1): Promise<void> {
    if (this.cadence === 'monthly') return Promise.resolve();
    return this.#setList(this.cadence, movedIds(this.state.lists[this.cadence], id, direction));
  }

  reorderTask(id: string, beforeId: string | null): Promise<void> {
    if (this.cadence === 'monthly') return Promise.resolve();
    return this.#setList(this.cadence, reorderedIds(this.state.lists[this.cadence], id, beforeId));
  }

  /** Renames a daily/weekly item. A renamed built-in becomes the player's own
   *  item in the same place, so the built-in returns to the picker; either way
   *  changed text clears the tick, as a renamed monthly goal does. */
  renameTask(id: string, value: string): Promise<void> {
    if (this.cadence === 'monthly') return Promise.resolve();
    const cadence = this.cadence;
    const list = this.state.lists[cadence];
    const index = list.indexOf(id);
    const text = goalText(value);
    if (index === -1 || !text || text === this.#task(id).title) return Promise.resolve();
    this.#forgetCompletion(cadence, id);
    if (this.state.custom[id]) {
      this.state.custom[id] = text;
    } else {
      const custom = `task-${this.state.nextGoalId}`;
      this.state.nextGoalId += 1;
      this.state.custom[custom] = text;
      this.state.lists[cadence] = list.map(entry => entry === id ? custom : entry);
    }
    return this.#save();
  }

  #setList(cadence: ListCadence, next: string[] | null): Promise<void> {
    if (!next) return Promise.resolve();
    this.state.lists[cadence] = next;
    return this.#save();
  }

  /** Puts back every default the player removed, after what is already listed. */
  restoreDefaults(): Promise<void> {
    if (this.cadence === 'monthly') return Promise.resolve();
    const list = this.state.lists[this.cadence];
    const missing = ROUTINE_TASKS[this.cadence].filter(id => !list.includes(id)).slice(0, MAX_TASKS - list.length);
    if (!missing.length) return Promise.resolve();
    this.state.lists[this.cadence] = [...list, ...missing];
    return this.#save();
  }

  /** Each list's next reset with what is still open on it, for the Calendar.
   *  A list with nothing open adds nothing, and completions from a period that
   *  has already reset no longer count. */
  calendarEvents(now: number): CalendarEvent[] {
    const events: CalendarEvent[] = [];
    for (const cadence of ['daily', 'weekly', 'monthly'] as const) {
      const items = cadence === 'monthly'
        ? this.state.monthlyGoals.map(goal => ({ id: goal.id, title: goal.text }))
        : this.state.lists[cadence].map(id => this.#task(id));
      const period = this.state.periods[cadence];
      const current = routinePeriodId(cadence, now);
      const done = new Set(period.id === current ? period.completed : []);
      const open = items.filter(item => !done.has(item.id)).map(item => item.title);
      if (!open.length) continue;
      events.push({
        id: `routine-${cadence}-${current}`, kind: 'routine',
        from: nextRoutinePeriod(cadence, now), to: null,
        text: { kind: 'routine', cadence, open, total: items.length },
        estimate: false, source: 'routine',
      });
    }
    return events;
  }

  get goalLimitReached(): boolean {
    return this.state.monthlyGoals.length >= MAX_GOALS;
  }

  get completed(): Set<string> {
    return new Set(this.state.periods[this.cadence].completed);
  }

  start(): void {
    if (this.#repairOnStart) {
      this.#repairOnStart = false;
      void this.#save();
    }
  }

  refresh(now = Date.now()): void {
    this.now = now;
    let changed = false;
    for (const cadence of ['daily', 'weekly', 'monthly'] as const) {
      const id = routinePeriodId(cadence, now);
      if (this.state.periods[cadence].id !== id) {
        this.state.periods[cadence] = { id, completed: [] };
        changed = true;
      }
    }
    if (changed) void this.#save();
  }

  select(cadence: RoutineCadence): void {
    this.cadence = cadence;
    this.refresh(this.now);
  }

  toggle(taskId: string, checked: boolean): Promise<void> {
    const period = this.state.periods[this.cadence];
    const next = new Set(period.completed);
    if (checked) next.add(taskId); else next.delete(taskId);
    period.completed = [...next];
    return this.#save();
  }

  addMonthlyGoal(value: string): Promise<void> {
    const text = goalText(value);
    if (!text || this.goalLimitReached) return Promise.resolve();
    this.state.monthlyGoals.push({ id: `goal-${this.state.nextGoalId}`, text });
    this.state.nextGoalId += 1;
    this.monthlyGoalDraft = '';
    return this.#save();
  }

  renameMonthlyGoal(id: string, value: string): Promise<void> {
    const goal = this.state.monthlyGoals.find(entry => entry.id === id);
    const text = goalText(value);
    if (!goal || !text || text === goal.text) return Promise.resolve();
    goal.text = text;
    this.#forgetCompletion('monthly', id);
    return this.#save();
  }

  removeMonthlyGoal(id: string): Promise<void> {
    const index = this.state.monthlyGoals.findIndex(entry => entry.id === id);
    if (index === -1) return Promise.resolve();
    this.state.monthlyGoals.splice(index, 1);
    this.#forgetCompletion('monthly', id);
    return this.#save();
  }

  moveMonthlyGoal(id: string, direction: -1 | 1): Promise<void> {
    return this.#setGoalOrder(movedIds(this.state.monthlyGoals.map(goal => goal.id), id, direction));
  }

  reorderMonthlyGoal(id: string, beforeGoalId: string | null): Promise<void> {
    return this.#setGoalOrder(reorderedIds(this.state.monthlyGoals.map(goal => goal.id), id, beforeGoalId));
  }

  #setGoalOrder(ids: string[] | null): Promise<void> {
    if (!ids) return Promise.resolve();
    const byId = new Map(this.state.monthlyGoals.map(goal => [goal.id, goal]));
    this.state.monthlyGoals = ids.map(id => byId.get(id)!);
    return this.#save();
  }

  retry(): Promise<void> {
    return this.#save();
  }

  #forgetCompletion(cadence: RoutineCadence, id: string): void {
    const period = this.state.periods[cadence];
    if (period.completed.includes(id)) period.completed = period.completed.filter(entry => entry !== id);
  }

  #save(): Promise<void> {
    this.#pending = JSON.stringify(this.state);
    if (!this.#drain) this.#drain = this.#drainWrites();
    return this.#drain;
  }

  async #drainWrites(): Promise<void> {
    this.saving = true;
    try {
      while (this.#pending) {
        const value = this.#pending;
        this.#pending = null;
        try {
          await this.#store.setSetting('routine-checklist', value);
          if (this.#store.getSetting('routine-checklist') !== value) throw new Error('write was not retained');
          this.saveError = '';
        } catch {
          this.saveError = t('routine.saveFailed');
        }
      }
    } finally {
      this.saving = false;
      this.#drain = null;
    }
  }
}
