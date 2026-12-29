import { afterEach, describe, expect, spyOn, test } from 'bun:test';
import { githubGet } from './pull-request';

describe('githubGet', () => {
  const stub = spyOn(globalThis, 'fetch');
  const waits: number[] = [];
  const get = githubGet('a/b', 'fixture', async (ms) => { waits.push(ms); });
  const answer = (...replies: Array<number | Error>) => {
    stub.mockReset();
    waits.length = 0;
    for (const reply of replies) {
      if (reply instanceof Error) stub.mockRejectedValueOnce(reply);
      else stub.mockResolvedValueOnce(Response.json({ body: 'x' }, { status: reply }));
    }
  };
  afterEach(() => { stub.mockReset(); });

  test('refuses an error answer instead of reading it as a pull request', async () => {
    for (const status of [401, 403, 404]) {
      answer(status);
      await expect(get('/pulls/7')).rejects.toThrow(`HTTP ${status}`);
      expect(waits).toEqual([]);
    }
  });

  test('retries a server or network failure', async () => {
    answer(502, new Error('timed out'), 200);
    expect(await get('/pulls/7')).toEqual({ body: 'x' });
    expect(waits).toEqual([2000, 4000]);
  });

  test('gives up when GitHub stays down', async () => {
    answer(502, 502, 502, 502);
    await expect(get('/pulls/7')).rejects.toThrow('HTTP 502');
    expect(stub).toHaveBeenCalledTimes(4);
  });
});
