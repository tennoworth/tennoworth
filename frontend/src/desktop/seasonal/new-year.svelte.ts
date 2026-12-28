const COUNTDOWN_MS = 10_000;
/** A player busy at midnight is still greeted until this long after it. */
const GREETING_MS = 3_600_000;
const CHECK_MS = 600_000;
const startOf = (year: number) => new Date(year, 0, 1).getTime();

/** Midnight on the player's own clock, for an app that was open before it. */
export class NewYear {
  /** Seconds left, during the last ten. */
  left = $state<number | null>(null);
  /** The year that has just begun, until its greeting is taken or goes stale. */
  begun = $state<number | null>(null);
  #awaited: number | null = null;
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor(private now: () => number = Date.now) {}

  start(): () => void {
    this.#check();
    return () => clearTimeout(this.#timer);
  }

  #check = (): void => {
    const now = this.now();
    const year = new Date(now).getFullYear();
    if (this.#awaited === year) this.begun = year;
    if (this.begun !== null && now - startOf(this.begun) >= GREETING_MS) this.begun = null;
    this.#awaited = year + 1;
    const remaining = startOf(year + 1) - now;
    const counting = remaining <= COUNTDOWN_MS;
    this.left = counting ? Math.ceil(remaining / 1000) : null;
    this.#timer = setTimeout(this.#check, counting ? remaining % 1000 || 1000 : Math.min(remaining - COUNTDOWN_MS, CHECK_MS));
  };
}
