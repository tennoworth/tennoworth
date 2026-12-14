import { expect, it } from 'vitest';
import { loadDomainEvaluator, MISSING_DOMAIN_WASM } from './domain-wasm';

it('names the build step when the module is missing, not a wasm compile error', async () => {
  const devServerFallback = () => Promise.resolve(new Response('<!doctype html><html></html>', { status: 200 }));
  await expect(loadDomainEvaluator(devServerFallback)).rejects.toThrow(MISSING_DOMAIN_WASM);
  await expect(loadDomainEvaluator(() => Promise.resolve(new Response('', { status: 404 })))).rejects.toThrow(MISSING_DOMAIN_WASM);
  await expect(loadDomainEvaluator(() => Promise.reject(new Error('offline')))).rejects.toThrow(MISSING_DOMAIN_WASM);
});
