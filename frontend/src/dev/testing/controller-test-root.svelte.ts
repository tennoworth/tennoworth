export function controllerTestRoot(setup: () => void): () => void {
  return $effect.root(setup);
}

export function reactiveBox<T>(initial: T): { value: T } {
  let value = $state(initial);
  return { get value() { return value; }, set value(next: T) { value = next; } };
}
