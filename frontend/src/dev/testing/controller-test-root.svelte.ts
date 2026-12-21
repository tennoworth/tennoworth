import { flushSync } from 'svelte';
import type { Attachment } from 'svelte/attachments';

export function controllerTestRoot(setup: () => void): () => void {
  return $effect.root(setup);
}

/** One reactive value for a test to drive a controller input with. */
export function reactiveBox<T>(initial: T): { value: T } {
  let value = $state(initial);
  return { get value() { return value; }, set value(next: T) { value = next; } };
}

/** Runs an attachment on an element as markup does; returns its teardown. */
export function attachTo<E extends EventTarget>(node: E, attachment: Attachment<E>): () => void {
  const stop = $effect.root(() => { $effect(() => attachment(node)); });
  flushSync();
  return stop;
}
