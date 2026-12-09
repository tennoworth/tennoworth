import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import passphraseCases from '../../../../tests/fixtures/passphrase-floor.json';
import ExportImportDialogs from './ExportImportDialogs.svelte';
import { encryptPayload, decryptPayload } from '../../adapters/encrypted-snapshot';
import type { OwnedRiven } from '../../domain/rivens';

vi.mock('../../adapters/encrypted-snapshot', () => ({
  encryptPayload: vi.fn(),
  decryptPayload: vi.fn(),
}));

const encryptedFile = JSON.stringify({
  format: 'wfminv-encrypted-v1',
  created: '2026-08-28T12:00:00.000Z',
  kdf: {},
  cipher: {},
  ciphertext: 'test',
});

const restoredPayload = {
  invName: 'restored inventory',
  ts: 1_777_374_400_000,
  owned: [['ash_prime_blueprint', { qty: 2 }]],
};

function inventory(count = 2) {
  return new Map(
    Array.from({ length: count }, (_, index) => [
      `item_${index}|`,
      { slug: `item_${index}`, subtype: null, count: 1, name: `Item ${index}`, type: 'Mods', kept_lvl: null, leveled: 0 },
    ]),
  );
}

function mount(owned = inventory(), rivens: OwnedRiven[] = []) {
  const onimport = vi.fn().mockResolvedValue(undefined);
  const view = render(ExportImportDialogs, {
    props: { owned, rivens, inventoryName: 'current', lastUpdated: 123, onimport },
  });
  return { ...view, onimport };
}

async function chooseBackup(container: HTMLElement) {
  const file = new File([encryptedFile], 'wfminv-backup.json', { type: 'application/json' });
  // jsdom's File implementation does not consistently expose Blob.text().
  Object.defineProperty(file, 'text', { value: vi.fn().mockResolvedValue(encryptedFile) });
  const input = container.querySelector('input[type="file"]') as HTMLInputElement;
  Object.defineProperty(input, 'files', { configurable: true, value: [file] });
  await fireEvent.change(input);
}

async function enterPassphrase() {
  await fireEvent.input(document.querySelector('input[autocomplete="current-password"]') as HTMLInputElement, {
    target: { value: 'correct horse battery staple' },
  });
}

beforeEach(() => {
  vi.mocked(decryptPayload).mockReset();
  Object.defineProperty(HTMLDialogElement.prototype, 'showModal', {
    configurable: true,
    value() { this.setAttribute('open', ''); },
  });
  Object.defineProperty(HTMLDialogElement.prototype, 'close', {
    configurable: true,
    value() { this.removeAttribute('open'); },
  });
});

afterEach(cleanup);

describe('encrypted inventory restore confirmation', () => {
  it('does not decrypt a non-empty inventory before explicit in-app confirmation', async () => {
    const { container, onimport } = mount(inventory(2));
    await chooseBackup(container);
    await enterPassphrase();

    await fireEvent.click(screen.getByRole('button', { name: 'Review restore' }));

    expect(screen.getByText('Replace current inventory?')).toBeTruthy();
    expect(screen.getByText(/current 2-item inventory/)).toBeTruthy();
    expect(screen.getByText(/wfminv-backup\.json/)).toBeTruthy();
    expect(document.querySelector('input[type="file"]')).toBeNull();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByText('Replace current inventory?').parentElement));
    expect(decryptPayload).not.toHaveBeenCalled();
    expect(onimport).not.toHaveBeenCalled();

    await fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    expect(screen.getByRole('button', { name: 'Review restore' })).toBeTruthy();
    await waitFor(() => expect(document.activeElement).toBe(document.querySelector('input[autocomplete="current-password"]')));
    expect((document.activeElement as HTMLInputElement).value).toBe('correct horse battery staple');
    expect(decryptPayload).not.toHaveBeenCalled();
  });

  it('decrypts and replaces only after Confirm restore', async () => {
    vi.mocked(decryptPayload).mockResolvedValue(restoredPayload);
    const { container, onimport } = mount(inventory(2));
    await chooseBackup(container);
    await enterPassphrase();

    await fireEvent.click(screen.getByRole('button', { name: 'Review restore' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm restore' }));

    await waitFor(() => expect(decryptPayload).toHaveBeenCalledTimes(1));
    expect(decryptPayload).toHaveBeenCalledWith(
      expect.objectContaining({ format: 'wfminv-encrypted-v1' }),
      'correct horse battery staple',
    );
    await waitFor(() => expect(onimport).toHaveBeenCalledTimes(1));
    expect(document.querySelector('dialog[open]')).toBeNull();
    const result = onimport.mock.calls[0][0];
    expect(result.invName).toBe('restored inventory');
    expect(result.ts).toBe(restoredPayload.ts);
    expect(result.ownedMap.get('ash_prime_blueprint|')).toEqual({
      qty: 2,
      slug: 'ash_prime_blueprint',
      subtype: null,
      leveled: 0,
    });
  });

  it('restores directly when there is no current inventory to replace', async () => {
    vi.mocked(decryptPayload).mockResolvedValue(restoredPayload);
    const { container, onimport } = mount(new Map());
    await chooseBackup(container);
    await enterPassphrase();

    expect(screen.queryByRole('button', { name: 'Review restore' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Decrypt' }));

    await waitFor(() => expect(decryptPayload).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(onimport).toHaveBeenCalledTimes(1));
    expect(screen.queryByText('Replace current inventory?')).toBeNull();
  });

  it('returns to the passphrase form without importing when decryption fails', async () => {
    vi.mocked(decryptPayload).mockRejectedValue(new Error('Wrong passphrase, or the file was modified.'));
    const { container, onimport } = mount(inventory(1));
    await chooseBackup(container);
    await enterPassphrase();

    await fireEvent.click(screen.getByRole('button', { name: 'Review restore' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm restore' }));

    await waitFor(() => {
      const openDialog = document.querySelector('dialog[open]') as HTMLDialogElement;
      expect(within(openDialog).getByRole('alert').textContent).toBe('Wrong passphrase, or the file was modified.');
    });
    expect(screen.getByRole('button', { name: 'Review restore' })).toBeTruthy();
    expect(onimport).not.toHaveBeenCalled();
  });
});

it.each(passphraseCases.filter(test => !test.accepted))('blocks export before encryption: $name', async ({ passphrase }) => {
  vi.mocked(encryptPayload).mockClear();
  const { component, container } = mount();
  component.openExport();
  const inputs = container.querySelectorAll('input[autocomplete="new-password"]');
  for (const input of inputs) await fireEvent.input(input, { target: { value: passphrase } });
  await fireEvent.submit(container.querySelector('form')!);
  expect(screen.getByRole('alert').textContent).toContain('at least 12 characters');
  expect(encryptPayload).not.toHaveBeenCalled();
});

// Rivens come only from a scan of the raw inventory, which the backup does not
// keep, so a backup without them cannot restore them at all.
const riven: OwnedRiven = {
  path: '/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare', compat: '/Lotus/Weapons/Example', slug: null, weaponName: null,
  rerolls: 2, lvl: 8, pol: null, buffs: [{ tag: 'WeaponDamageAmountMod', value: 0.5 }], curses: [], veiled: false,
};

it('an export carries the rivens with the inventory', async () => {
  vi.mocked(encryptPayload).mockReset().mockResolvedValue({} as never);
  Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:backup'), revokeObjectURL: vi.fn() });
  const { component, container } = mount(inventory(1), [riven]);
  component.openExport();
  for (const input of container.querySelectorAll('input[autocomplete="new-password"]')) await fireEvent.input(input, { target: { value: 'correct horse battery staple' } });
  await fireEvent.submit(container.querySelector('form')!);
  await waitFor(() => expect(encryptPayload).toHaveBeenCalledTimes(1));
  expect(vi.mocked(encryptPayload).mock.calls[0][0]).toMatchObject({ rivens: [riven] });
});

it.each([
  ['restores the rivens a backup carries', { ...restoredPayload, rivens: [riven] }, [riven]],
  ['restores a backup made before rivens with none', restoredPayload, []],
  // A bad entry saved here would break every view that reads rivens until the next scan.
  ['drops entries that are not whole rivens', { ...restoredPayload, rivens: [null, { ...riven, compat: 5 }, riven] }, [riven]],
])('%s', async (_name, payload, expected) => {
  vi.mocked(decryptPayload).mockResolvedValue(payload);
  const { container, onimport } = mount(new Map());
  await chooseBackup(container);
  await enterPassphrase();
  await fireEvent.click(screen.getByRole('button', { name: 'Decrypt' }));
  await waitFor(() => expect(onimport).toHaveBeenCalledTimes(1));
  expect(onimport.mock.calls[0][0].rivens).toEqual(expected);
});
