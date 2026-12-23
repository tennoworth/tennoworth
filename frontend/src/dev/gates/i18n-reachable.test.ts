import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { SECTIONS } from '../../desktop/gaming/sections';
import { PRESENCE_CHOICES } from '../../desktop/presence/presence';
import { OPTIONAL_TASKS, ROUTINE_TASKS } from '../../desktop/routines/controller.svelte';
import { APP_ICON_CHOICES } from '../../desktop/settings/app-icon.svelte';
import { SHARING_LEVELS } from '../../contracts/sharing';
import { EN } from '../../i18n/en';

// A message no code can ask for is dead weight in every catalog and every
// translation round. A key is reachable when its name appears as a string in
// the source, or when a registered template call can produce it.
//
// Each `prefix${x}suffix` template must be registered below. A template whose
// prefix is a whole namespace (`gaming.${s}`) would otherwise vouch for every
// key in it, so it lists the values its variable takes, imported from the
// source so a dropped value drops its key too; a deeper prefix names a family
// of its own and may cover the family.
const FAMILY = 'family';
const TASKS: readonly string[] = [ROUTINE_TASKS, OPTIONAL_TASKS].flatMap((lists) => Object.values(lists).flat());
const SHARED = SHARING_LEVELS.slice(1);
const TEMPLATES: Record<string, typeof FAMILY | readonly string[]> = {
  'sharing.${}': SHARING_LEVELS,
  'sharing.${}.hint': SHARING_LEVELS,
  'sharing.${}.kind': SHARED,
  'sharing.${}.what': SHARED,
  'sharing.${}.more': SHARED,
  'sharing.now.${}': [...SHARING_LEVELS, 'pricesOnly'],
  'gaming.${}': SECTIONS,
  'presence.${}': PRESENCE_CHOICES,
  'icon.${}': APP_ICON_CHOICES,
  'icon.${}.hint': APP_ICON_CHOICES,
  'auth.platform.${}': FAMILY,
  'baro.verdict.${}': FAMILY,
  'baro.hint.${}': FAMILY,
  'build.end.${}': FAMILY,
  'build.path.${}': FAMILY,
  'buyers.error.${}': FAMILY,
  'cal.boost.${}': FAMILY,
  'cal.kind.${}': FAMILY,
  'cal.official.${}': FAMILY,
  'cal.source.${}': FAMILY,
  'cal.view.${}': FAMILY,
  'demand.phrase.${}': FAMILY,
  'note.cat.${}': FAMILY,
  'report.failed.${}': ['unconfirmed', 'busy', 'refused', 'earlier'],
  'report.closed.${}': ['sent', 'unconfirmed', 'busy', 'refused', 'earlier'],
  'note.go.${}': FAMILY,
  'notify.label.${}': FAMILY,
  'notify.timing.${}': FAMILY,
  'offer.place.${}': FAMILY,
  'offer.verdict.${}': FAMILY,
  'presence.hint.${}': PRESENCE_CHOICES,
  'problems.failed.${}': FAMILY,
  'relic.rarity.${}': FAMILY,
  'routine.about.${}': FAMILY,
  'routine.cadence.${}': FAMILY,
  'routine.task.${}': TASKS,
  'routine.task.${}.detail': TASKS,
  'settings.basis.${}': FAMILY,
  'settings.health.${}': FAMILY,
  'settings.overlay.${}': FAMILY,
};

const SRC = resolve(import.meta.dirname, '../..');

function sources(dir: string, out: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) {
      // Dev-only code (previews, test helpers) does not make a key reachable.
      if (![join(SRC, 'i18n', 'en'), join(SRC, 'i18n', 'locales'), join(SRC, 'dev')].includes(path)) sources(path, out);
    } else if (/\.(ts|svelte)$/.test(name) && !/\.test\.ts$/.test(name)) {
      out.push(path);
    }
  }
  return out;
}

function scan() {
  const literals = new Set<string>();
  const templates = new Map<string, string>();
  for (const file of sources(SRC)) {
    const text = readFileSync(file, 'utf8');
    for (const m of text.matchAll(/['"`]([a-zA-Z][\w-]*(?:\.[\w-]+)+)['"`]/g)) literals.add(m[1]!);
    for (const m of text.matchAll(/`([a-zA-Z][\w.-]*\.)\$\{[^}`]*\}([\w.-]*)`/g)) {
      templates.set(`${m[1]}\${}${m[2]}`, file.slice(SRC.length + 1));
    }
  }
  return { literals, templates };
}

function reachedBy(template: string, rule: typeof FAMILY | readonly string[], key: string): boolean {
  const [prefix = '', suffix = ''] = template.split('${}');
  if (!key.startsWith(prefix) || !key.endsWith(suffix) || key.length <= prefix.length + suffix.length) return false;
  // A family's variable is one segment: `a.${}` does not vouch for `a.x.detail`.
  const middle = key.slice(prefix.length, key.length - suffix.length);
  return rule === FAMILY ? !middle.includes('.') : rule.includes(middle);
}

describe('English messages', () => {
  const { literals, templates } = scan();

  it('register every template call that builds a message key', () => {
    const unregistered = [...templates].filter(([t]) => !(t in TEMPLATES)).map(([t, file]) => `${t} in ${file}`);
    expect(unregistered).toEqual([]);
  });

  it('register only templates the source still has', () => {
    expect(Object.keys(TEMPLATES).filter((t) => !templates.has(t))).toEqual([]);
  });

  it('leave a family to its template alone', () => {
    // A key reached as a plain string is not the family's to vouch for: when
    // that string goes, the family would keep the key alive.
    const shared = Object.entries(TEMPLATES).filter(([, rule]) => rule === FAMILY)
      .flatMap(([t]) => Object.keys(EN).filter((key) => literals.has(key) && reachedBy(t, FAMILY, key)).map((key) => `${key} (under ${t})`));
    expect(shared.map((s) => `${s} is also a plain string; give the template a member list or move the key`)).toEqual([]);
  });

  it('list the members of every namespace-wide template', () => {
    const wide = Object.entries(TEMPLATES).filter(([t, rule]) => rule === FAMILY && !t.split('${}')[0]!.slice(0, -1).includes('.'));
    expect(wide.map(([t]) => `${t} covers a whole namespace; list the values its variable takes`)).toEqual([]);
  });

  it('are all reachable from the source', () => {
    const unreachable = Object.keys(EN).filter((key) => !literals.has(key)
      && !Object.entries(TEMPLATES).some(([t, rule]) => reachedBy(t, rule, key)));
    expect(unreachable).toEqual([]);
  });

  it('do not let a namespace-wide template vouch for its neighbours', () => {
    expect(reachedBy('gaming.${}', TEMPLATES['gaming.${}']!, 'gaming.sell')).toBe(true);
    expect(reachedBy('gaming.${}', TEMPLATES['gaming.${}']!, 'gaming.suggest')).toBe(false);
    expect(reachedBy('cal.kind.${}', FAMILY, 'cal.kind.anything')).toBe(true);
    expect(reachedBy('cal.kind.${}', FAMILY, 'cal.kind.anything.detail')).toBe(false);
    expect(reachedBy('icon.${}.hint', TEMPLATES['icon.${}.hint']!, 'icon.blue')).toBe(false);
  });
});
