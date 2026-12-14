import { readCached, writeCached, purgeRetiredCaches, type SlimCatalog } from './catalog-cache';
import type { Catalogs } from '../contracts/catalogs';

const WFSTAT_CATALOG_URL = '/wfstat-catalog.json';

/** Load the slim item catalog: IndexedDB cache (24 h TTL) first, then the
 *  baked same-origin /wfstat-catalog.json. */
export async function loadCatalogs(): Promise<Catalogs> {
  // Reclaim rows from retired cache keys. Fire-and-forget: bumping the key
  // invalidates the old row but leaves it on disk, and this is the only code
  // path that still knows the old names.
  void purgeRetiredCaches();

  // Cheap path: IndexedDB cache (24 h TTL); its slim
  // (uniqueName, name, category) triples keep the stored payload to a fraction
  // of the ~5 MB raw catalog.
  const cached = await readCached();
  if (cached && Array.isArray(cached)) {
    return { uniqueToInfo: new Map(cached) };
  }

  const r = await fetch(WFSTAT_CATALOG_URL);
  if (!r.ok) throw new Error(`wfstat-catalog.json responded ${r.status} - rebuild the snapshot (tennoworth-pipeline build)`);
  // Already in slim [uniqueName, {name, category}] form - baked that way.
  const slim = (await r.json()) as SlimCatalog;
  if (!Array.isArray(slim)) throw new Error('wfstat-catalog.json is not an array');

  // Fire-and-forget; don't block first paint on the write.
  void writeCached(slim);
  return { uniqueToInfo: new Map(slim) };
}
