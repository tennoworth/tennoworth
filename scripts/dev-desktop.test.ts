import { describe, expect, test } from 'bun:test';
import { join } from 'node:path';
import { DEV_IDENTIFIER, buildEnv, devConfigDir, devTargetDir, devTauriConfig, runEnv } from './dev-desktop.ts';
import { ROOT, read } from './lib/repo.ts';

describe('dev-desktop', () => {
  test('the dev identity differs from every shipped one', () => {
    const shipped = ['rust/tennoworth-desktop/tauri.conf.json', 'rust/tennoworth-desktop/tauri.ocr-test.conf.json'].map(
      (path) => (JSON.parse(read(path)) as { identifier: string }).identifier,
    );
    expect(shipped).not.toContain(DEV_IDENTIFIER);
  });

  test('the merged config loads the dev server under the dev identity', () => {
    expect(JSON.parse(devTauriConfig(5199))).toEqual({
      identifier: DEV_IDENTIFIER,
      productName: 'TennoWorth Dev',
      build: { devUrl: 'http://127.0.0.1:5199/' },
    });
  });

  test('the build turns off self-update and never writes the ordinary target', () => {
    const env = buildEnv(5181, {});
    expect(env.TENNOWORTH_DEV_BUILD).toBe('1');
    expect(env.CARGO_TARGET_DIR).toBe(join(ROOT, 'rust', 'target', 'dev-profile'));
    expect(devTargetDir({ CARGO_TARGET_DIR: '/big/target' })).toBe(join('/big/target', 'dev-profile'));
    expect(devTargetDir({ CARGO_TARGET_DIR: 'tgt' })).toBe(join(ROOT, 'rust', 'tgt', 'dev-profile'));
  });

  test('sign-in and its journal move out of the shared wfminv directory', () => {
    const linux = devConfigDir({ XDG_CONFIG_HOME: '/cfg' }, 'linux', '/home/p');
    expect(linux).toBe(join('/cfg', DEV_IDENTIFIER));
    expect(devConfigDir({}, 'linux', '/home/p')).toBe(join('/home/p', '.config', DEV_IDENTIFIER));
    expect(devConfigDir({ APPDATA: 'C:\\Users\\p\\AppData\\Roaming' }, 'win32', 'C:\\Users\\p')).toBe(
      join('C:\\Users\\p\\AppData\\Roaming', DEV_IDENTIFIER),
    );
    expect(runEnv(linux, {}).TENNOWORTH_JWT_PATH).toBe(join(linux, 'wfminv', 'wfm-jwt.enc'));
    expect(runEnv(linux, { TENNOWORTH_JWT_PATH: '/elsewhere.enc' }).TENNOWORTH_JWT_PATH).toBe('/elsewhere.enc');
    expect(runEnv(linux, {}).TENNOWORTH_LOG_FILE).toBe(join(linux, 'logs', 'desktop.jsonl'));
  });
});
