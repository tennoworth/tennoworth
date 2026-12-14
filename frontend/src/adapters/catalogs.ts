import { readCached, writeCached, purgeRetiredCaches, type SlimCatalog } from './catalog-cache';
import type { Catalogs } from '../contracts/catalogs';

const WFSTAT_CATALOG_URL = '/wfstat-catalog.json';

export async function loadCatalogs(): Promise<Catalogs> {
  void purgeRetiredCaches();

  const cached = await readCached();
  if (cached && Array.isArray(cached)) {
    return { uniqueToInfo: new Map(cached) };
  }

  const r = await fetch(WFSTAT_CATALOG_URL);
  if (!r.ok) throw new Error(`wfstat-catalog.json responded ${r.status} - rebuild the snapshot (tennoworth-pipeline build)`);
  const slim = (await r.json()) as SlimCatalog;
  if (!Array.isArray(slim)) throw new Error('wfstat-catalog.json is not an array');

  void writeCached(slim);
  return { uniqueToInfo: new Map(slim) };
}
