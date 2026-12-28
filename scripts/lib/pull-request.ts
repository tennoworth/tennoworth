interface PullRequestEvent {
  pull_request?: { number: number };
  repository?: { full_name: string };
}

export interface PullRequest {
  number: number;
  draft?: boolean;
  user?: { login: string } | null;
  body?: string | null;
  base?: { ref: string };
}

export type Get = (path: string) => Promise<unknown>;

const ATTEMPTS = 4;

export function githubGet(repository: string, token: string, sleep: (ms: number) => Promise<unknown> = Bun.sleep): Get {
  const request = (path: string) =>
    fetch(`https://api.github.com/repos/${repository}${path}`, {
      headers: {
        Accept: 'application/vnd.github+json',
        Authorization: `Bearer ${token}`,
        'User-Agent': 'tennoworth-ci',
        'X-GitHub-Api-Version': '2022-11-28',
      },
      signal: AbortSignal.timeout(20_000),
    });
  return async (path) => {
    for (let attempt = 1; ; attempt++) {
      let failure: string;
      try {
        const response = await request(path);
        if (response.ok) return await response.json();
        failure = `HTTP ${response.status}`;
        if (response.status < 500) attempt = ATTEMPTS;
      } catch (error) {
        failure = String(error);
      }
      if (attempt >= ATTEMPTS) throw new Error(`GET ${path}: ${failure}`);
      await sleep(1000 * 2 ** attempt);
    }
  };
}

export async function getAll<T>(get: Get, path: string): Promise<T[]> {
  const all: T[] = [];
  for (let page = 1; ; page++) {
    const items = await get(`${path}?per_page=100&page=${page}`) as T[];
    all.push(...items);
    if (items.length < 100) return all;
  }
}

export async function currentPullRequest(connect = githubGet): Promise<{ pr: PullRequest; get: Get } | undefined> {
  const eventPath = process.env.GITHUB_EVENT_PATH;
  if (!eventPath) return undefined;
  const event = await Bun.file(eventPath).json() as PullRequestEvent;
  if (!event.pull_request) return undefined;
  const token = process.env.GITHUB_TOKEN;
  if (!token || !event.repository) throw new Error('set GITHUB_TOKEN to read the pull request as it is now');
  const get = connect(event.repository.full_name, token);
  return { pr: await get(`/pulls/${event.pull_request.number}`) as PullRequest, get };
}
