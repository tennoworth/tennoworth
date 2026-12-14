import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { installNative, MISSING_NATIVE } from '../../domain/native';

const path = resolve(import.meta.dirname, '../../generated/market-domain-web.wasm');
let bytes: Uint8Array<ArrayBuffer>;
try {
  bytes = new Uint8Array(readFileSync(path));
} catch (error) {
  throw new Error(`${MISSING_NATIVE} (${String(error)})`);
}
installNative(bytes);
