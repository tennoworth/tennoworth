import type { EncryptedBlob } from './generated/desktop';

export type { EncryptedBlob };

/** The shipped envelope marker; the full envelope is validated natively. */
const ENCRYPTED_FORMAT = 'wfminv-encrypted-v1';

/** Synchronous pre-screen before the passphrase step; Rust validates the whole
 *  envelope (parameters, sizes, padding) when decrypting. */
export function isEncrypted(value: unknown): value is EncryptedBlob {
  return !!(value && typeof value === 'object' && (value as { format?: unknown }).format === ENCRYPTED_FORMAT);
}

// Native code counts Unicode scalar values, so astral characters count once.
export function hasMinimumPassphraseLength(passphrase: string): boolean {
  return [...passphrase].length >= 12;
}
