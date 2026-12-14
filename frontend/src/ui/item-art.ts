/** Item pictures come from the Warframe wiki, downloaded and re-served by our
 *  host, never loaded from the wiki directly. */
type TauriInternals = { convertFileSrc?: (path: string, protocol?: string) => string };

export type ArtSize = 'small' | 'large';
type Index = Record<ArtSize, Record<string, unknown>>;

let index: Promise<Index> | null = null;

function table(value: unknown): Record<string, unknown> {
  return value && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, unknown>) : {};
}

function loadIndex(): Promise<Index> {
  index ??= fetch('/item-art.json')
    .then((r) => (r.ok ? r.json() : null))
    .then((body: unknown) => {
      const doc = table(body);
      return { small: table(doc.items), large: table(doc.large) };
    })
    .catch(() => ({ small: {}, large: {} }));
  return index;
}

function desktopArt(): TauriInternals['convertFileSrc'] | null {
  const internals = (globalThis as { __TAURI_INTERNALS__?: TauriInternals }).__TAURI_INTERNALS__;
  return typeof internals?.convertFileSrc === 'function' ? internals.convertFileSrc : null;
}

export async function itemArtUrl(slug: string, size: ArtSize = 'small'): Promise<string | null> {
  if (!slug) return null;
  const convert = desktopArt();
  if (convert) return convert(size === 'large' ? `large/${slug}` : slug, 'art');
  const path = (await loadIndex())[size][slug];
  return typeof path === 'string' && /^item-art\/[\w.-]+$/.test(path) ? `/${path}` : null;
}
