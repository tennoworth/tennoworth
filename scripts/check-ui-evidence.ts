#!/usr/bin/env bun
// Refuses a pull request that changes what players see without before / after
// images, or a "No images: <reason>" line in its body.
//
// Usage: bun scripts/check-ui-evidence.ts (reads GITHUB_EVENT_PATH, GITHUB_TOKEN)
import { currentPullRequest, getAll, type Get, type PullRequest } from './lib/pull-request';

const UI_COMPARE_HEADING = '### UI before / after';
const IMAGE = /!\[[^\]]*\]\(\s*https:\/\/|<img\s[^>]*src=|https:\/\/github\.com\/user-attachments\/assets\//i;
const WAIVER = /^\s*(?:[-*]\s+)?\**No images:\**[ \t]*[^\s*].*$/im;

interface Comment { user?: { login: string } | null; body?: string | null }

const visible = (text?: string | null) => (text ?? '').replace(/`[^`\n]+`/g, 'code').replace(/<!--[\s\S]*?(?:-->|$)/g, '');

export const changesUi = (path: string) =>
  path.startsWith('frontend/src/') && !/^frontend\/src\/(admin|dev)\//.test(path) && /\.(svelte|css)$/.test(path);

export const applies = (pr: PullRequest) => !pr.draft && pr.base?.ref === 'develop';

export function hasEvidence(pr: PullRequest, comments: Comment[]): boolean {
  const body = visible(pr.body);
  if (IMAGE.test(body) || WAIVER.test(body)) return true;
  return comments.some((comment) => {
    const text = visible(comment.body);
    const counts = text.startsWith(UI_COMPARE_HEADING) || (!!pr.user && comment.user?.login === pr.user.login);
    return counts && IMAGE.test(text);
  });
}

export async function missingEvidence(pr: PullRequest, get: Get): Promise<string[]> {
  if (!applies(pr)) return [];
  const files = await getAll<{ filename: string }>(get, `/pulls/${pr.number}/files`);
  const ui = files.map((file) => file.filename).filter(changesUi);
  if (!ui.length || hasEvidence(pr, await getAll<Comment>(get, `/issues/${pr.number}/comments`))) return [];
  return ui;
}

async function main(): Promise<number> {
  const current = await currentPullRequest();
  if (!current) {
    console.error('check-ui-evidence: set GITHUB_EVENT_PATH to a pull_request event payload');
    return 2;
  }
  const { pr, get } = current;
  if (!applies(pr)) {
    console.log(`check-ui-evidence: skipped for ${pr.draft ? 'a draft; it runs when the pull request is marked ready' : `a pull request into ${pr.base?.ref}`}`);
    return 0;
  }
  const ui = await missingEvidence(pr, get);
  if (ui.length) {
    console.error('check-ui-evidence: this changes what players see, with no before / after images:');
    for (const path of ui.slice(0, 10)) console.error(`  ${path}`);
    if (ui.length > 10) console.error(`  and ${ui.length - 10} more`);
    console.error(`From frontend/, run: bun scripts/ui-compare.ts --route '<changed URL>' --pr ${pr.number}`);
    console.error('then re-run this check or edit the description, which starts it again. If nothing visible changed, add "No images: <reason>" to the description.');
    return 1;
  }
  console.log('check-ui-evidence: ok');
  return 0;
}

if (import.meta.main) process.exit(await main());
