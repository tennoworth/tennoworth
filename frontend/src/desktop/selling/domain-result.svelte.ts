import { humanError } from '../../contracts/errors';

export class DomainResult<T> {
  value = $state<T>() as T;
  phase = $state<'idle' | 'loading' | 'done' | 'error'>('idle');
  error = $state<string | null>(null);
  private generation = 0;

  constructor(private empty: () => T) {
    this.value = empty();
  }

  clear() {
    this.generation += 1;
    this.value = this.empty();
    this.phase = 'idle';
    this.error = null;
  }

  /**
   * `keep` leaves the last value, or the last error, in place until the new
   * result lands: a notice and its Retry stay put while the retry runs, so a
   * player's focus on Retry is not dropped.
   */
  start(load: () => Promise<T>, { keep = false }: { keep?: boolean } = {}): () => void {
    const generation = ++this.generation;
    if (!keep) {
      this.value = this.empty();
      this.error = null;
    }
    this.phase = 'loading';
    void Promise.resolve().then(load).then(value => {
      if (generation !== this.generation) return;
      this.value = value;
      this.error = null;
      this.phase = 'done';
    }).catch(error => {
      if (generation !== this.generation) return;
      this.error = humanError(error);
      this.phase = 'error';
    });
    return () => { if (generation === this.generation) this.generation += 1; };
  }
}
