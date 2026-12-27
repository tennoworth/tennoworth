import { expect, test, type Locator, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import baroFixture from '../../../tests/fixtures/notifications/baro.json' with { type: 'json' };
import rewardFixture from '../../../tests/fixtures/relic-ocr/result.json' with { type: 'json' };
import mainWindow from '../../../tests/fixtures/main-window.json' with { type: 'json' };

// The committed snapshot is refreshed at every desktop release, so its own age
// cannot be what makes the shell show a stale market.
const baseMarket = JSON.parse(readFileSync(new URL('../../public/market.json', import.meta.url), 'utf8'));

// Text placed on a filled title rail must take the rail's own pair; a rule
// written for --panel (a count, a glyph) vanishes at ~1.2:1 on the bar.
async function unreadableRailText(page: Page) {
  return page.evaluate(() => {
    const rgb = (value: string) => value.match(/[\d.]+/g)!.map(Number);
    const luminance = ([r, g, b]: number[]) => [r, g, b].map(v => v / 255)
      .map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4)
      .reduce((sum, v, i) => sum + v * [.2126, .7152, .0722][i], 0);
    const background = (element: Element | null) => {
      for (; element; element = element.parentElement) {
        const colour = rgb(getComputedStyle(element).backgroundColor);
        if ((colour[3] ?? 1) > .5) return colour;
      }
      return [255, 255, 255];
    };
    const rails = '.wrap.tw > .rail, .picks-head, .card > h3:first-child, .faq > h2, .modal > header, dialog.cryptobox header, .routine-advice > summary, .keep-head';
    return [...document.querySelectorAll(rails.split(', ').flatMap(rail => [rail, `${rail} *`]).join(', '))].filter(element => {
      const text = [...element.childNodes].some(node => node.nodeType === Node.TEXT_NODE && node.textContent!.trim());
      if (!text || !element.getClientRects().length) return false;
      const a = luminance(rgb(getComputedStyle(element).color)), b = luminance(background(element));
      return (Math.max(a, b) + .05) / (Math.min(a, b) + .05) < 4.5;
    }).map(element => element.textContent!.trim());
  });
}

// The desktop preview keeps booting after the load event that goto and reload
// resolve on: main.ts awaits the stub runtime and then lazy-imports the shell,
// so on CI's cold dev server module requests are still in flight. Every WebKit
// failure of these routine tests in CI since 2026-09-14 (six of them) was a
// reload here: page.reload stuck or raising "internal error", or a shell that
// never mounted after it. A reload therefore starts and ends on a mounted shell.
async function previewShell(page: Page) {
  await expect(page.locator('.sidebar').getByRole('button', { name: /^Routines/ })).toBeVisible({ timeout: 30_000 });
}
async function reloadPreview(page: Page) {
  await previewShell(page);
  await page.reload();
  await previewShell(page);
}

// Red is for invalid data and blocked calculations; no status tag is either.
async function redTags(page: Page) {
  return page.locator('.tag:visible').evaluateAll(tags => {
    const probe = document.createElement('span');
    probe.style.color = 'var(--bad)';
    document.body.append(probe);
    const bad = getComputedStyle(probe).color;
    probe.remove();
    return tags.filter(tag => getComputedStyle(tag).color === bad).map(tag => tag.textContent!.trim());
  });
}

// Single-choice groups share one selected state: the ink inversion.
async function unevenSelection(page: Page) {
  return page.locator('[role="group"] > [aria-pressed="true"]:visible, [role="radiogroup"] > [aria-checked="true"]:visible, [role="tablist"] > [aria-selected="true"]:visible').evaluateAll(options => {
    const probe = document.createElement('span');
    probe.style.background = 'var(--ink-bar)';
    document.body.append(probe);
    const ink = getComputedStyle(probe).backgroundColor;
    probe.remove();
    return options.filter(option => getComputedStyle(option).backgroundColor !== ink).map(option => option.textContent!.trim());
  });
}

const views = ['Sell', 'Trade Session', 'Set picks', 'Relics', 'Rivens', 'Baro', 'Routines', 'Meta Drift', 'My orders', 'Price watches', 'Ledger', 'FAQ', 'Settings'];

test('in-game notice is a passive, transparent card whose lines stay inside it', async ({ page }, testInfo) => {
  await page.goto('/?preview-desktop&surface=game-notice');
  await page.waitForFunction(() => typeof window.__TENNOWORTH_GAME_NOTICE__ === 'function');
  // The window is the card: Rust sizes it to 420x88 on a 1080p game.
  await page.setViewportSize({ width: 420, height: 88 });
  await page.evaluate(() => window.__TENNOWORTH_GAME_NOTICE__?.({
    id: 'notification-1', title: 'TennoWorth price watch',
    detail: 'A Very Long Prime Set Name That Cannot Fit is listed at 110p (you wanted ≤ 120p)',
    hint: 'Whisper copied · press Ctrl+V in chat',
  }));
  const card = page.locator('.card');
  await expect(card).toBeVisible();
  const outside = await card.evaluate(el => {
    const box = el.getBoundingClientRect();
    return [...el.children].filter(line => {
      const r = line.getBoundingClientRect();
      return r.left < box.left || r.right > box.right + 0.5 || r.bottom > box.bottom + 0.5 || line.scrollHeight > line.clientHeight + 1;
    }).map(line => line.textContent);
  });
  expect(outside).toEqual([]);
  await expect(page.locator('.surface')).toHaveCSS('pointer-events', 'none');
  await expect(page.locator('body')).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
  await page.screenshot({ path: testInfo.outputPath('game-notice.png') });
  await page.evaluate(() => window.__TENNOWORTH_GAME_NOTICE__?.(null));
  await expect(card).toHaveCount(0);
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} migrated screens retain content and shared control targets`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme });
    // A Tuesday: from Thursday to Sunday the Sell view adds a weekend line under
    // Top picks, which would fail the compact-rail check below on those days only.
    const tuesday = new Date('2026-11-17T12:00:00Z');
    await page.clock.setFixedTime(tuesday);
    const market = { ...baseMarket, updated_at: new Date(tuesday.getTime() - 4 * 86_400_000).toISOString() };
    await page.route('**/market.json', route => route.fulfill({ json: market }));
    await page.goto('/?preview-desktop&sample');
    await expect(page.locator('.shell')).toBeVisible();
    await expect(page.locator('.statusbar .tag.stale'), 'a days-old snapshot is flagged as a caution, not a dot').toHaveText(/stale/i);
    for (const view of views) {
      await page.locator('.sidebar').getByRole('button', { name: new RegExp('^' + view) }).click();
      for (const width of [1200, 320]) {
        await page.setViewportSize({ width, height: 600 });
        if (view === 'Sell' && width === 1200) {
          const header = await page.locator('.picks-head').boundingBox();
          const toggle = await page.locator('.picks-head .rail-toggle').boundingBox();
          const inset = await page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize) / 2);
          expect(header!.height, 'Top Picks stays a compact single-control rail').toBeLessThanOrEqual(toggle!.height + inset + 1);
          const pickCount = Number.parseInt(await page.locator('.picks-title .picks-count').innerText(), 10);
          expect(pickCount, 'sample inventory keeps a bounded Top Picks set').toBeGreaterThan(0);
          expect(pickCount, 'sample inventory keeps a bounded Top Picks set').toBeLessThanOrEqual(5);
        }
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1)).toBe(true);
        const small = await page.locator('.btn:visible').evaluateAll(buttons => buttons.filter(button => {
          const box = button.getBoundingClientRect();
          return box.width < 23.5 || box.height < 23.5;
        }).map(button => button.textContent));
        expect(small, `${view} shared control targets at ${width}`).toEqual([]);
        const collapsed = await page.locator('main table:visible th').evaluateAll(headers => headers.filter(header => {
          // Hidden by the fit steps (and named in the fit note), not collapsed.
          if (header.getClientRects().length === 0) return false;
          return header.textContent?.trim() && header.getBoundingClientRect().width < 20;
        }).map(header => header.textContent));
        expect(collapsed, `${view} column headings at ${width}`).toEqual([]);
        if (width === 1200 && ['Sell', 'Trade Session', 'Set picks', 'Baro'].includes(view)) {
          // Each view opens with its own title; healthy keep rules are one quiet strip below it.
          // Views stay mounted once visited; only the pane on screen counts.
          const title = await page.locator('main .view-header:visible').first().boundingBox();
          const keeping = await page.getByRole('region', { name: 'What I’m keeping', exact: true }).filter({ visible: true }).boundingBox();
          expect(keeping!.y, `${view} title precedes the keep strip`).toBeGreaterThan(title!.y);
          expect(keeping!.height, `${view} healthy keep strip stays compact`).toBeLessThanOrEqual(80);
        }
        if (width === 1200) {
          expect(await unreadableRailText(page), `${view} rail text`).toEqual([]);
          expect(await redTags(page), `${view} tags`).toEqual([]);
          expect(await unevenSelection(page), `${view} selected options`).toEqual([]);
          if (theme === 'dark') {
            const filledRails = await page.locator('.wrap.tw > .rail:visible, .picks-head:visible').evaluateAll(rails => {
              const probe = document.createElement('span');
              probe.style.background = 'var(--ink-bar)';
              document.body.append(probe);
              const ink = getComputedStyle(probe).backgroundColor;
              probe.remove();
              return rails.filter(rail => getComputedStyle(rail).backgroundColor === ink).map(rail => rail.textContent!.trim().slice(0, 40));
            });
            expect(filledRails, `${view}: the ink fill is reserved for selected state in dark mode`).toEqual([]);
          }
        }
        await page.screenshot({ path: testInfo.outputPath(`${view.replaceAll(' ', '-')}-${theme}-${width}.png`) });
      }
    }
  });
}

// The look's ink fill on primaries once outranked the disabled rule, so a
// disabled Add watch, List or Scan game still read as clickable.
test('disabled primary actions drop the ink fill in both themes', async ({ page }) => {
  const looksDisabled = (button: Locator) => button.evaluate(element => {
    element.setAttribute('disabled', '');
    const probe = document.createElement('span');
    probe.style.background = 'var(--ink-bar)';
    document.body.append(probe);
    const ink = getComputedStyle(probe).backgroundColor;
    probe.remove();
    const style = getComputedStyle(element);
    return { filled: style.backgroundColor === ink, dotted: style.borderTopStyle === 'dotted', opacity: style.opacity };
  });
  const expected = { filled: false, dotted: true, opacity: '1' };
  for (const theme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample');
    await previewShell(page);
    const list = page.getByRole('button', { name: 'List on WFM', exact: true });
    await expect(list).toBeEnabled();
    expect(await looksDisabled(list), `${theme} List CTA`).toEqual(expected);
    await page.locator('.refresh-trigger').first().click();
    expect(await looksDisabled(page.getByTestId('desktop-scan')), `${theme} Scan game`).toEqual(expected);
    await page.keyboard.press('Escape');
    await page.locator('.sidebar').getByRole('button', { name: /^Price watches/ }).click();
    const add = page.getByRole('button', { name: 'Add watch' });
    await expect(add).toBeDisabled();
    expect(await looksDisabled(add), `${theme} Add watch`).toEqual(expected);
  }
});

test('hosted rails keep readable text in both themes', async ({ page }) => {
  for (const theme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('about:blank');
    await page.goto('/#community-usage');
    await expect(page.locator('#community-usage')).toBeVisible();
    expect(await unreadableRailText(page), `hosted ${theme}`).toEqual([]);
    expect(await redTags(page), `hosted ${theme} tags`).toEqual([]);
    expect(await unevenSelection(page), `hosted ${theme} selected options`).toEqual([]);
    const rail = await page.locator('#community-usage > .rail').boundingBox();
    await page.getByRole('button', { name: 'Riven dispositions' }).click();
    const reference = await page.getByTestId('dispo-changes').locator('.rail').boundingBox();
    expect(rail!.height, 'an h2 rail matches the h3 rails').toBeLessThanOrEqual(reference!.height + 1);
  }
});

test('Sell columns fit by default and the Columns menu adds, remembers and resets a column', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?preview-desktop&sample');
  const table = page.locator('.scroll').filter({ has: page.locator('th', { hasText: 'Priority' }) }).first();
  expect(await table.evaluate(node => node.scrollWidth <= node.clientWidth + 1), 'Default columns fit at 1440').toBe(true);
  const heads = page.locator('main table thead th');
  await expect(heads.filter({ hasText: /^Ducats$/ })).toHaveCount(0);
  await page.getByRole('button', { name: 'Columns ▾' }).click();
  const menu = page.getByRole('group', { name: 'Visible columns' });
  await menu.getByRole('checkbox', { name: 'Ducats' }).check();
  await expect(heads.filter({ hasText: /^Ducats$/ })).toHaveCount(1);
  await page.keyboard.press('Escape');
  await expect(menu).toHaveCount(0);
  // The choice belongs to the preset: another preset keeps its own columns,
  // and coming back restores the choice.
  const scope = page.getByRole('group', { name: 'Scope preset' });
  await scope.getByRole('button', { name: 'Spares', exact: true }).click();
  await expect(heads.filter({ hasText: /^Ducats$/ })).toHaveCount(0);
  await scope.getByRole('button', { name: 'Default', exact: true }).click();
  await expect(heads.filter({ hasText: /^Ducats$/ })).toHaveCount(1);
  await page.getByRole('button', { name: 'Columns ▾' }).click();
  await page.getByRole('button', { name: 'Reset to preset' }).click();
  await expect(heads.filter({ hasText: /^Ducats$/ })).toHaveCount(0);
});

// Sorting lived on <th onclick> with a 14px "?" floating over the previous
// column, so neither the sort nor the help was reachable by keyboard.
test('Sell headers sort by keyboard and the Column guide explains every visible column', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?preview-desktop&sample');
  const results = page.locator('.wrap.results');
  const priority = results.getByRole('columnheader', { name: /^Priority/ });
  await expect(priority).toHaveAttribute('aria-sort', 'descending');
  const sortByAsk = results.getByRole('button', { name: 'Low ask', exact: true });
  await sortByAsk.focus();
  await page.keyboard.press('Enter');
  const ask = results.getByRole('columnheader', { name: /^Low ask/ });
  await expect(ask).toHaveAttribute('aria-sort', 'descending');
  await expect(priority).toHaveAttribute('aria-sort', 'none');
  await expect(results.locator('.count')).toContainText('Low ask ↓');
  const asks = await results.locator('tbody td.col-low_sell').allInnerTexts();
  const values = asks.map(text => Number.parseFloat(text)).filter(Number.isFinite);
  expect(values, 'rows follow the keyboard sort').toEqual([...values].sort((a, b) => b - a));
  await page.keyboard.press('Enter');
  await expect(ask).toHaveAttribute('aria-sort', 'ascending');
  await expect(results.getByRole('columnheader', { name: 'Trend' })).not.toHaveAttribute('aria-sort', /./);
  await expect(results.locator('th button button, th .info-btn'), 'no control nested in a header button').toHaveCount(0);
  const sortButtons = results.locator('thead th button.sort');
  for (let i = 0; i < await sortButtons.count(); i++) {
    const button = sortButtons.nth(i);
    await button.click();
    const spill = await button.evaluate(element => {
      const cell = element.closest('th')!, style = getComputedStyle(cell), range = document.createRange();
      range.selectNodeContents(element);
      return range.getBoundingClientRect().width - (cell.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight));
    });
    expect(spill, `${await button.innerText()} fits its column with the sort arrow`).toBeLessThanOrEqual(0.5);
  }

  const opener = results.getByRole('button', { name: 'Column guide' });
  await opener.focus();
  await page.keyboard.press('Enter');
  const guide = page.getByRole('dialog', { name: 'Column guide' });
  await expect(guide).toBeVisible();
  const headers = (await results.locator('thead th').allInnerTexts()).map(text => text.replace(/[↓↑]/g, '').trim());
  const terms = await guide.locator('dt').allInnerTexts();
  expect(terms.map(term => term.toLowerCase()), 'one entry per visible column with help').toEqual(headers.filter(h => h !== 'Played').map(h => h.toLowerCase()));
  await expect(guide).toContainText('Priority ranking, not expected plat/day');
  await expect(guide).toContainText('Sellable copies × the clearing price, what each copy would likely sell for');
  await page.keyboard.press('Escape');
  await expect(guide).toBeHidden();
  await expect(opener).toBeFocused();
});

test('first run leads with the scan and keeps utilities in the header', async ({ page }) => {
  await page.goto('/?preview-desktop');
  const main = page.locator('main');
  await expect(main.getByRole('button').first()).toHaveAttribute('data-testid', 'desktop-scan');
  await expect(main.getByRole('button', { name: 'Send feedback', exact: true })).toHaveCount(0);
  await page.getByRole('button', { name: 'More ▾', exact: true }).click();
  for (const name of ['Check for updates', 'Send feedback']) await expect(page.getByRole('button', { name, exact: true })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: 'More ▾', exact: true })).toBeFocused();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
});

test('hosted Meta Drift shows a top ten, expands in place, and keeps Δ share in view on a phone', async ({ page }) => {
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto('/#meta-drift');
    const drift = page.getByTestId('meta-drift');
    await expect(drift.locator('tbody tr')).toHaveCount(10);
    const delta = drift.locator('thead th', { hasText: 'Δ share' });
    const box = await delta.boundingBox();
    expect(box!.x + box!.width, `Δ share visible at ${width}`).toBeLessThanOrEqual(width);
  }
  const drift = page.getByTestId('meta-drift');
  await drift.getByRole('button', { name: /^Show all \d+$/ }).click();
  expect(await drift.locator('tbody tr').count()).toBeGreaterThan(10);
  // Expanding is in place, not a preference: a fresh visit is trimmed again.
  // Asserted on the rows once the market loads, not on page height - a height
  // budget read before load passed by racing, and one read after load goes
  // stale whenever another hosted section is added.
  await page.reload();
  await expect(page.getByTestId('meta-drift').locator('tbody tr')).toHaveCount(10);
});

// At 320x480 the strip, nav and sidebar foot pushed the first decision to
// 346px of a 480px window. The foot now follows the workspace on narrow
// windows and sits under the sidebar on wide ones. The strip's own height
// depends on the snapshot (a Baro countdown adds a row), so the check is on
// what sits between the strip and the view, not on a pixel position.
test('a short phone-width window reaches the view before the project links', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 480 });
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  const heading = page.locator('main .view-header h2').first();
  const nav = (await page.locator('aside.sidebar nav').first().boundingBox())!;
  const aside = (await page.locator('aside.sidebar').boundingBox())!;
  expect(aside.y + aside.height - (nav.y + nav.height), 'only the nav row sits between the strip and the view').toBeLessThanOrEqual(8);
  expect((await heading.boundingBox())!.y).toBeGreaterThanOrEqual(aside.y + aside.height);
  const foot = page.locator('.sfoot');
  const main = page.locator('main.workspace');
  expect((await foot.boundingBox())!.y).toBeGreaterThanOrEqual((await main.boundingBox())!.y + (await main.boundingBox())!.height - 1);
  await expect(page.getByRole('heading', { level: 1, name: 'TennoWorth' })).toBeAttached();
  await expect(foot.getByRole('button', { name: 'Send feedback' })).toBeAttached();

  await page.setViewportSize({ width: 1440, height: 900 });
  const sidebar = (await page.locator('aside.sidebar').boundingBox())!;
  const wideFoot = (await foot.boundingBox())!;
  expect(wideFoot.x).toBe(sidebar.x);
  expect(wideFoot.width).toBe(sidebar.width);
  expect(wideFoot.y).toBeGreaterThanOrEqual(sidebar.y + sidebar.height - 1);
  expect(wideFoot.y + wideFoot.height).toBeLessThanOrEqual(901);
});

test('theme radio navigation and listing-review focus stay keyboard accessible', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await page.locator('.sidebar').getByRole('button', { name: /^Settings/ }).click();
  const modes = page.getByRole('radiogroup', { name: 'Colour mode' });
  await modes.getByRole('radio', { name: 'Light', exact: true }).click();
  await page.keyboard.press('ArrowRight');
  await expect(modes.getByRole('radio', { name: 'Dark', exact: true })).toBeFocused();
  await expect(page.locator('html')).toHaveAttribute('data-mode', 'dark');
  await page.keyboard.press('Home');
  await expect(modes.getByRole('radio', { name: 'Light', exact: true })).toHaveAttribute('aria-checked', 'true');
  await page.locator('.sidebar').getByRole('button', { name: /^Sell/ }).click();
  const trigger = page.getByRole('button', { name: 'List on WFM', exact: true });
  await trigger.click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();
  // The review opens on its title, where no single key changes the batch.
  const title = dialog.getByRole('heading', { name: 'List on warframe.market' });
  await expect(title).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  expect(await dialog.evaluate(node => node.contains(document.activeElement))).toBe(true);
  await title.focus();
  await page.keyboard.press('Tab');
  expect(await dialog.evaluate(node => node.contains(document.activeElement))).toBe(true);
  await dialog.getByRole('button', { name: 'Close', exact: true }).focus();
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press('Tab');
  await expect(dialog.getByRole('button', { name: 'Close', exact: true })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(dialog).not.toBeVisible();
  await expect(trigger).toBeFocused();
});

test('reward overlay keeps complete names and scaled cards inside their slots', async ({ page }, testInfo) => {
  await page.goto('/?preview-desktop&surface=relic-overlay');
  await page.waitForFunction(() => typeof window.__TENNOWORTH_RELIC_OVERLAY_UPDATE__ === 'function');
  for (const width of [1280, 1920]) {
    await page.setViewportSize({ width, height: 720 });
    for (const scale of [1, 1.5]) {
      await page.evaluate(({ fixture, scale }) => window.__TENNOWORTH_RELIC_OVERLAY_UPDATE__?.({ ...fixture, scale }), { fixture: rewardFixture, scale });
      await expect(page.locator('.reward')).toHaveCount(3);
      const failures = await page.locator('.reward').evaluateAll(cards => cards.filter(card => {
        const slot = card.getBoundingClientRect();
        const inner = card.querySelector('.inner')!.getBoundingClientRect();
        const name = card.querySelector('.name')!;
        return inner.left < slot.left - 1 || inner.right > slot.right + 1 || inner.bottom > innerHeight + 1
          || name.scrollWidth > name.clientWidth + 1 || name.scrollHeight > name.clientHeight + 1;
      }).map(card => card.textContent));
      expect(failures).toEqual([]);
      await expect(page.locator('.overlay')).toHaveCSS('pointer-events', 'none');
      await expect(page.locator('body')).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
      await page.screenshot({ path: testInfo.outputPath(`reward-${width}-${scale}.png`) });
    }
  }
  await page.goto('/');
  await expect(page.locator('html')).not.toHaveClass(/relic-overlay-surface/);
  await expect(page.locator('body')).not.toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} settings groups keep aligned controls and preserve edits on resize`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample');
    await page.locator('.sidebar').getByRole('button', { name: /^Settings/ }).click();
    const settings = page.locator('.settings');
    const recognition = settings.getByRole('checkbox', { name: /Enable local screen recognition/ });
    await recognition.check();
    await expect(page.locator('#overlay-shortcut')).toBeEnabled();
    await page.locator('#overlay-shortcut').fill('Ctrl+Shift+P');
    await page.locator('#overlay-shortcut').press('Tab');
    await settings.getByText('Troubleshooting: diagnostics and display requirements').click();
    await settings.getByRole('checkbox', { name: /Save local recognition diagnostics/ }).check();
    await expect(settings.getByRole('button', { name: 'Open diagnostics', exact: true })).toBeVisible();
    for (const width of [1440, 761, 760, 320]) {
      await page.setViewportSize({ width, height: 480 });
      await expect(page.locator('#overlay-shortcut')).toHaveValue('Ctrl+Shift+P');
      const bounds = await settings.locator(':scope > section').evaluateAll(sections => sections.map(section => {
        const box = section.getBoundingClientRect();
        return { left: box.left, right: box.right };
      }));
      // Automatic scan, Selling, Relic reward overlay, Notifications, WFM
      // account, Appearance, Updates, and Privacy & sharing. The count guards
      // against a section silently disappearing; the shared bounds below are
      // what this test is about.
      expect(bounds).toHaveLength(8);
      for (const box of bounds) {
        expect(box.left).toBeCloseTo(bounds[0].left, 0);
        expect(box.right).toBeCloseTo(bounds[0].right, 0);
      }
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    }
    await recognition.uncheck();
    await expect(page.locator('#overlay-shortcut')).toBeDisabled();
    await expect(page.locator('#overlay-scale')).toBeDisabled();
    await expect(settings.getByRole('button', { name: 'Preview overlay', exact: true })).toBeDisabled();
    await recognition.check();
    await expect(page.locator('#overlay-shortcut')).toHaveValue('Ctrl+Shift+P');
  });
}

test('selling tables label pick facts and retain readable item identities', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?preview-desktop&sample');
  await page.locator('.sidebar').getByRole('button', { name: /^Sell/ }).click();
  const picks = page.getByRole('region', { name: 'Top picks', exact: true });
  await expect(picks.getByRole('columnheader')).toHaveText(['Item', 'Actions', 'Low ask', 'Trend', 'Vol 48h', 'Why list now']);
  for (const selector of ['.picks-table td:first-child', '.results tbody td:first-child']) {
    const widths = await page.locator(selector).evaluateAll(cells => cells.map(cell => cell.getBoundingClientRect().width));
    expect(widths.length).toBeGreaterThan(0);
    for (const width of widths) expect(width).toBeGreaterThanOrEqual(319);
  }
  // The banner above the results appears once the snapshot is stale, so the
  // table's distance from the top is not fixed. Bring it into view before
  // asserting the horizontal scroll reveals the last column.
  const scroll = page.locator('.results > .scroll');
  await scroll.scrollIntoViewIfNeeded();
  await scroll.evaluate(el => { el.scrollLeft = el.scrollWidth; });
  await expect(page.getByRole('columnheader', { name: /Stack value/ })).toBeInViewport();
});

// A long pick name (Ivara Prime Neuroptics Blueprint) once wrapped its second
// line back under the item picture instead of beside it.
// Tables fit their pane in shared steps (ui/table-fit.ts): narrow first, then
// hide ranked columns with a note naming them. Sideways scrolling inside a
// table used to start at the default 1200px window and hid Sell's Stack value.
// A table refits a frame after its box resizes. A busy browser can take longer
// than a fixed pause to get there: WebKit on a loaded runner, cold-loading the
// page and its view-rules module, once still showed the previous width's step.
// So a table counts as overflowing only if it has not fitted within five
// seconds; one that never fits still fails.
async function overflowingTables(page: Page) {
  const measure = () => page.locator('.scroll:has(> table)').evaluateAll(boxes => boxes
    .filter(box => (box as HTMLElement).offsetParent && box.scrollWidth > box.clientWidth + 1)
    .map(box => `${box.getAttribute('aria-label') ?? box.querySelector('th')?.textContent?.trim()}: +${box.scrollWidth - box.clientWidth}px at step ${(box as HTMLElement).dataset.fit}`));
  const deadline = Date.now() + 5_000;
  let overflowing = await measure();
  while (overflowing.length && Date.now() < deadline) {
    await page.waitForTimeout(100);
    overflowing = await measure();
  }
  return overflowing;
}

test('every desktop table fits its pane from the minimum window up', async ({ page }) => {
  // One of the suite's longest tests (10-30 s locally). Four CI workers sharing
  // four cores stretched one like it past the default limit, so all get triple.
  test.slow();
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=', 'base64');
  await page.route('**/item-art/*', route => route.fulfill({ body: png, contentType: 'image/png' }));
  await page.route('**/item-art.json', route => route.fulfill({
    json: { items: Object.fromEntries(Object.keys(baseMarket.items).map(slug => [slug, 'item-art/test.png'])) },
  }));
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  const sidebar = page.locator('.sidebar');
  const views = await sidebar.getByRole('button').evaluateAll(buttons => buttons
    .map(button => button.textContent?.trim().split(/\s+/)[0] ?? '')
    .filter(Boolean));
  const failures: string[] = [];
  for (const width of [960, 1080, 1200, 1440, 1920]) {
    await page.setViewportSize({ width, height: 800 });
    for (const view of views) {
      const button = sidebar.getByRole('button', { name: new RegExp(`^${view}`) }).first();
      if (!(await button.isVisible())) continue;
      await button.click();
      await page.waitForTimeout(150);
      failures.push(...(await overflowingTables(page)).map(f => `${width}px ${view} - ${f}`));
    }
  }
  expect(failures).toEqual([]);
  // At the minimum window Sell keeps its decision columns and says what it hid.
  await page.setViewportSize({ width: 960, height: 800 });
  await sidebar.getByRole('button', { name: /^Sell/ }).click();
  const inventory = page.locator('.scroll:has(> table.fit-planned)');
  await expect(inventory).toHaveAttribute('data-fit-note', /^Hidden to fit this window: .*Trend/);
  for (const kept of ['Item', 'Own', 'Priority', 'Low ask', 'Stack value']) {
    await expect(inventory.locator('thead th', { hasText: new RegExp(`^${kept}`) })).toBeVisible();
  }
  await expect(inventory.locator('thead th', { hasText: /^Trend/ })).toHaveCount(0);
  await page.setViewportSize({ width: 1920, height: 800 });
  await expect(inventory).not.toHaveAttribute('data-fit-note', /./);
});

// Only the workspace scrolls above 900px. Content positioned against the page
// instead (a screen-reader label in Settings) once let the whole app scroll up
// and leave an empty band under it.
test('the desktop page itself never scrolls; only the workspace does', async ({ page }) => {
  // One of the suite's longest tests (10-30 s locally). Four CI workers sharing
  // four cores stretched one like it past the default limit, so all get triple.
  test.slow();
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  const sidebar = page.locator('.sidebar');
  const views = await sidebar.getByRole('button').evaluateAll(buttons => buttons
    .map(button => button.textContent?.trim().split(/\s+/)[0] ?? '')
    .filter(Boolean));
  const failures: string[] = [];
  for (const [width, height] of [[mainWindow.min_width, mainWindow.min_height], [mainWindow.width, mainWindow.height], [1920, 1080]]) {
    await page.setViewportSize({ width, height });
    for (const view of views) {
      const button = sidebar.getByRole('button', { name: new RegExp(`^${view}`) }).first();
      if (!(await button.isVisible())) continue;
      await button.click();
      await page.waitForTimeout(150);
      const extra = await page.evaluate(() => {
        const root = document.scrollingElement!;
        return { down: root.scrollHeight - root.clientHeight, across: root.scrollWidth - root.clientWidth };
      });
      if (extra.down > 0 || extra.across > 0) failures.push(`${width}x${height} ${view}: ${extra.down}px down, ${extra.across}px across`);
    }
  }
  expect(failures).toEqual([]);
});

// tennoworth-desktop opens its window at this size (shell/window_size.rs).
test('the opening window shows every view in the sidebar and its foot', async ({ page }) => {
  await page.setViewportSize({ width: mainWindow.width, height: mainWindow.height });
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  const layout = await page.evaluate(() => {
    const sidebar = document.querySelector('.sidebar')!;
    const foot = document.querySelector('.sfoot')!.getBoundingClientRect();
    const scrolled = [sidebar, ...sidebar.querySelectorAll('*')]
      .filter(element => element.scrollHeight > element.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(element).overflowY)).length;
    const lastView = [...sidebar.querySelectorAll('button')].at(-1)!.getBoundingClientRect().bottom;
    return { scrolled, lastView, footTop: foot.top, footBottom: foot.bottom, height: innerHeight };
  });
  expect(layout.scrolled, 'no part of the sidebar scrolls').toBe(0);
  expect(layout.lastView).toBeLessThanOrEqual(layout.footTop);
  expect(layout.footBottom).toBeLessThanOrEqual(layout.height);
});

test('every hosted table fits from phone width up', async ({ page }) => {
  // A table that never fits waits out overflowingTables at each of 12 sizes.
  test.slow();
  const failures: string[] = [];
  for (const url of ['/', '/?q=prime']) {
    await page.goto(url);
    await expect(page.locator('.scroll:has(> table)').first()).toBeVisible({ timeout: 30_000 });
    for (const width of [320, 375, 600, 768, 1024, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      await page.waitForTimeout(150);
      failures.push(...(await overflowingTables(page)).map(f => `${url} ${width}px - ${f}`));
    }
  }
  expect(failures).toEqual([]);
});

test('a picture opens the viewer with its name ready to copy, and the name still opens warframe.market', async ({ page, browserName }) => {
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=', 'base64');
  await page.route('**/item-art/*', route => route.fulfill({ body: png, contentType: 'image/png' }));
  await page.route('**/item-art.json', route => route.fulfill({
    json: {
      items: Object.fromEntries(Object.keys(baseMarket.items).map(slug => [slug, 'item-art/small.png'])),
      large: Object.fromEntries(Object.keys(baseMarket.items).map(slug => [slug, 'item-art/large.png'])),
    },
  }));
  await page.route('**/item-text.json', route => route.fulfill({
    json: { items: Object.fromEntries(Object.keys(baseMarket.items).map(slug => [slug, { stats: ['+20% Critical Chance for every 20 Health drained.'], description: 'Drains health to sharpen the next magazine.' }])) },
  }));
  if (browserName === 'chromium') await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  await page.locator('.sidebar').getByRole('button', { name: /^Sell/ }).click();
  await page.getByRole('button', { name: 'Visual', exact: true }).first().click();
  const picture = page.locator('.results').getByRole('button', { name: /^Show the picture of / }).first();
  await expect(picture).toBeVisible();
  const name = (await picture.getAttribute('aria-label'))!.replace('Show the picture of ', '');
  const row = picture.locator('xpath=ancestor::tr');
  await expect(row.getByRole('link', { name, exact: true })).toHaveAttribute('href', /warframe\.market\/items\//);

  await picture.click();
  const viewer = page.getByRole('dialog', { name });
  await expect(viewer).toBeVisible();
  await expect(viewer.locator('.stage img')).toHaveAttribute('src', /item-art\/large\.png$/);
  await expect(viewer.getByRole('textbox', { name: 'Item name' })).toHaveText(name);
  await expect(viewer.getByRole('link', { name: 'Open on warframe.market' })).toHaveAttribute('href', /warframe\.market\/items\//);
  const text = viewer.getByRole('textbox', { name: 'Item description' });
  await expect(text).toHaveText(/\+20% Critical Chance for every 20 Health drained\.\s*Drains health to sharpen the next magazine\./);
  await expect(viewer.getByText('At max rank')).toBeVisible();
  await viewer.getByRole('button', { name: 'Copy name' }).click();
  await expect(viewer.getByRole('status')).toHaveText('Name copied. Paste it into trade chat.');
  if (browserName === 'chromium') expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(name);
  await viewer.getByRole('button', { name: 'Copy description' }).click();
  await expect(viewer.getByRole('status')).toHaveText('Description copied.');
  if (browserName === 'chromium') expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('+20% Critical Chance for every 20 Health drained. Drains health to sharpen the next magazine.');
  await viewer.getByRole('button', { name: 'Copy both' }).click();
  await expect(viewer.getByRole('status')).toHaveText('Name and description copied.');
  if (browserName === 'chromium') expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(`${name}: +20% Critical Chance for every 20 Health drained. Drains health to sharpen the next magazine.`);
  for (const width of [320, 1440]) {
    await page.setViewportSize({ width, height: 480 });
    const box = (await viewer.boundingBox())!;
    expect(box.x >= 0 && box.x + box.width <= width, `viewer inside a ${width}px window`).toBe(true);
  }
  await page.keyboard.press('Escape');
  await expect(viewer).toBeHidden();
  await expect(picture).toBeFocused();
});

test('a ranked mod shows every rank with its cost, like the wiki stats table', async ({ page }) => {
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=', 'base64');
  await page.route('**/item-art/*', route => route.fulfill({ body: png, contentType: 'image/png' }));
  await page.route('**/item-art.json', route => route.fulfill({
    json: { items: Object.fromEntries(Object.keys(baseMarket.items).map(slug => [slug, 'item-art/small.png'])) },
  }));
  const ranks = [0, 1, 2].map(rank => [`+${10 + 2 * rank}% Critical Chance for every 20 Health drained.`, 'Capped at 360%.']);
  await page.route('**/item-text.json', route => route.fulfill({
    json: { items: Object.fromEntries(Object.keys(baseMarket.items).map(slug => [slug, { stats: ranks[2], ranks, drain: 2, description: 'Drains health to sharpen the next magazine.' }])) },
  }));
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  await page.locator('.sidebar').getByRole('button', { name: /^Sell/ }).click();
  await page.getByRole('button', { name: 'Visual', exact: true }).first().click();
  await page.locator('.results').getByRole('button', { name: /^Show the picture of / }).first().click();
  const viewer = page.getByRole('dialog');
  const table = viewer.getByRole('table', { name: 'Stats by rank' });
  await expect(table).toBeVisible();
  await expect(table.getByRole('columnheader')).toHaveText(['Rank', 'Effect', 'Cost']);
  const rows = table.locator('tbody tr');
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(0)).toHaveText(/^0\s*\+10% Critical Chance for every 20 Health drained\.\s*Capped at 360%\.\s*2$/);
  await expect(rows.nth(2)).toHaveText(/^2\s*\+14% Critical Chance.*\s*4$/);
  await expect(viewer.getByRole('textbox', { name: 'Item description' })).toHaveText('Drains health to sharpen the next magazine.');
  await expect(viewer.getByText('At max rank')).toHaveCount(0);
  for (const width of [320, 1440]) {
    await page.setViewportSize({ width, height: 480 });
    const box = (await viewer.boundingBox())!;
    expect(box.x >= 0 && box.x + box.width <= width, `viewer inside a ${width}px window`).toBe(true);
    const grid = (await table.boundingBox())!;
    expect(grid.x >= box.x && grid.x + grid.width <= box.x + box.width, `rank table inside the viewer at ${width}px`).toBe(true);
  }
});

test('item names wrap beside their pictures, never under them', async ({ page }) => {
  // A 1x1 PNG for every item, so each row draws a picture.
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=', 'base64');
  await page.route('**/item-art/*', route => route.fulfill({ body: png, contentType: 'image/png' }));
  await page.route('**/item-art.json', async route => {
    const market = JSON.parse(readFileSync(new URL('../../public/market.json', import.meta.url), 'utf8')) as { items: Record<string, unknown> };
    await route.fulfill({ json: { items: Object.fromEntries(Object.keys(market.items).map(slug => [slug, 'item-art/test.png'])) } });
  });
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  await page.locator('.sidebar').getByRole('button', { name: /^Sell/ }).click();
  await page.getByRole('button', { name: 'Visual', exact: true }).first().click();
  const pictures = page.locator('.picks-table .item-art img, .results .item-art img');
  await expect(pictures.first()).toBeVisible();
  for (const width of [360, 800, 1200]) {
    await page.setViewportSize({ width, height: 800 });
    const under = await page.locator('.item-art').evaluateAll(slots => slots
      .filter(slot => (slot as HTMLElement).offsetParent !== null)
      .flatMap(slot => {
        const art = slot.getBoundingClientRect();
        const text = slot.nextElementSibling;
        return [...(text?.getClientRects() ?? [])]
          .filter(line => line.width > 0 && line.left < art.right - 0.5)
          .map(() => text?.textContent?.trim().slice(0, 40));
      }));
    expect({ width, under }).toEqual({ width, under: [] });
  }
});

// Top Picks was a 1024px table with List in its last column, so any window
// narrower than ~1100px had to scroll sideways to act on a pick.
test('a pick can be listed without scrolling sideways at any width', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  const picks = page.getByRole('region', { name: 'Top picks', exact: true });
  for (const width of [320, 560, 800, 1100, 1440]) {
    await page.setViewportSize({ width, height: 700 });
    const list = picks.getByRole('button', { name: /^List .+ on WFM$/ }).first();
    const hide = picks.getByRole('button', { name: /^Hide .+ for this session$/ }).first();
    await list.scrollIntoViewIfNeeded();
    const scroller = picks.locator('.scroll');
    expect(await scroller.evaluate(element => element.scrollLeft), `${width}px needs no sideways scroll`).toBe(0);
    const edge = (await scroller.boundingBox())!;
    for (const control of [list, hide]) {
      const box = (await control.boundingBox())!;
      expect(box.x + box.width, `${width}px keeps the pick actions inside the panel`).toBeLessThanOrEqual(edge.x + edge.width + 0.5);
    }
  }
});

test('page background keeps fine repeating tiles on tall WebKit surfaces', async ({ browser }) => {
  const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
  try {
    // A tall standalone document reproduces WebKit’s page-sized raster while
    // loading the same production background styles.
    await page.route('**/background-probe', route => route.fulfill({
      contentType: 'text/html',
      body: `<!doctype html><html data-look="yorha" data-mode="dark"><head><link rel="stylesheet" href="/src/app.css"></head><body style="height:auto;min-height:100%"><main style="height:1700px;width:80%;margin:auto;background:var(--panel)"></main></body></html>`,
    }));
    await page.goto('/background-probe');
    const background = await page.screenshot();
    // The grid is faint enough that the default colour tolerance hides distortion.
    expect(background).toMatchSnapshot('background-Dark.png', { threshold: 0, maxDiffPixelRatio: 0.002 });
  } finally { await page.close(); }
});

// Speech input and screen readers reach a control by its visible label, so
// the accessible name has to contain it; several overrode it ("Threshold
// (plat)" under "Target price (p)") or announced only a glyph ("✎", "ON").
test('fields and order actions are named by what they show', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  const sidebar = page.locator('.sidebar');
  await sidebar.getByRole('button', { name: /^Price watches/ }).click();
  await expect(page.getByRole('combobox', { name: 'Notify when' })).toBeVisible();
  await expect(page.getByRole('spinbutton', { name: 'Target price (p)' })).toBeVisible();
  await sidebar.getByRole('button', { name: /^Meta Drift/ }).click();
  await expect(page.getByRole('group', { name: 'Movement' })).toBeVisible();
  await expect(page.getByRole('textbox', { name: 'Equipment' })).toBeVisible();
  await expect(page.getByRole('combobox', { name: 'Category' })).toBeVisible();
  await sidebar.getByRole('button', { name: /^My orders/ }).click();
  const listings = page.getByRole('region', { name: 'My WFM listings' });
  await expect(listings.getByRole('textbox', { name: 'Filter orders by name' })).toBeVisible();
  await expect(listings.getByRole('button', { name: 'Edit price for Pyrana Prime Set' })).toBeVisible();
  await expect(listings.getByRole('button', { name: 'ON: Pyrana Prime Set is visible to buyers' })).toBeVisible();
  await listings.getByRole('button', { name: 'Edit price for Pyrana Prime Set' }).click();
  await expect(listings.getByRole('spinbutton', { name: 'New price for Pyrana Prime Set' })).toBeVisible();
  await listings.getByRole('button', { name: 'Cancel price edit' }).click();
});

test('narrow order filters stay reachable and routines remain an actionable checklist', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  for (const theme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: theme });
    for (const width of [320, 761, 1440]) {
      await page.setViewportSize({ width, height: 480 });
      await page.locator('.sidebar').getByRole('button', { name: /^My orders/ }).click();
      const orderBounds = await page.locator('.orders').boundingBox();
      const filterBounds = await page.locator('.orders .ui-segmented button').evaluateAll(buttons => buttons.map(button => {
        const box = button.getBoundingClientRect();
        return { right: box.right, height: box.height, clipped: button.scrollHeight > button.clientHeight + 1 };
      }));
      for (const button of filterBounds) {
        expect(button.right).toBeLessThanOrEqual(orderBounds!.x + orderBounds!.width - 1);
        expect(button.height).toBeGreaterThanOrEqual(24);
        expect(button.clipped).toBe(false);
      }
      await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
      const checklist = page.locator('.routine-checklist');
      const tribute = checklist.getByRole('checkbox', { name: /Claim the Daily Tribute/ });
      await expect(tribute).toBeVisible();
      if (await tribute.isChecked()) await tribute.uncheck();
      await expect(checklist.getByText('0 of 5 complete')).toBeVisible();
      await tribute.check();
      await expect(checklist.getByText('1 of 5 complete')).toBeVisible();
      await page.getByRole('button', { name: 'Monthly' }).click();
      await expect(page.getByText(/not a Warframe reset schedule/)).toBeVisible();
      const goal = page.getByLabel('Add a monthly goal');
      await goal.fill('Prepare an intentionally unfinished monthly goal draft');
      await page.locator('.sidebar').getByRole('button', { name: /^Sell/ }).click();
      await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
      await page.getByRole('button', { name: 'Monthly' }).click();
      await expect(goal).toHaveValue('Prepare an intentionally unfinished monthly goal draft');
      await page.getByRole('button', { name: 'Daily' }).click();
      await expect(tribute).toBeChecked();
    }
  }
});

// "32p total" read as a sum you would receive; it is the expected value of
// cracking every owned copy, and one crack can land anywhere.
test('relic totals read as expected value across the owned copies', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  await page.locator('.sidebar').getByRole('button', { name: /^Relics/ }).click();
  // Which relics are worth cracking follows the snapshot, so check every row's
  // wording against its own decision rather than assuming the first row's.
  const prices = page.locator('.relic-table tbody tr td.price');
  await expect(prices.first()).toBeVisible();
  const cells = await prices.evaluateAll(tds => tds.map(td => ({ title: td.getAttribute('title') ?? '', text: td.textContent ?? '' })));
  for (const cell of cells) {
    if (/Selling all \d+ intact/.test(cell.title)) continue;
    expect(cell.title).toMatch(/Expected value of cracking every one you own/);
    expect(cell.text).toMatch(/≈\d+p/);
  }
  await expect(page.locator('.relic-table')).not.toContainText(/\dp total/);
});

test('monthly goals add, rename and remove individually', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  for (const theme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: theme });
    await page.evaluate(() => localStorage.removeItem('routine-checklist'));
    await reloadPreview(page);
    await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
    await page.getByRole('button', { name: 'Monthly' }).click();
    await expect(page.getByText(/Add a monthly goal to build/)).toBeVisible();

    const add = page.getByLabel('Add a monthly goal');
    for (const text of ['List ranked mods', 'Prepare Prime sets']) {
      await add.fill(text);
      await page.getByRole('button', { name: 'Add goal' }).click();
    }
    await expect(page.getByRole('checkbox', { name: /List ranked mods/ })).toBeVisible();
    await expect(page.getByRole('checkbox', { name: /Prepare Prime sets/ })).toBeVisible();
    await expect(add).toHaveValue('');

    await page.getByRole('checkbox', { name: /List ranked mods/ }).check();
    await expect(page.getByText('1 of 2 complete')).toBeVisible();

    await page.getByRole('button', { name: 'Edit List ranked mods' }).click();
    const editor = page.getByLabel('Goal text');
    await expect(editor).toHaveValue('List ranked mods');
    expect((await editor.boundingBox())!.width).toBeGreaterThan(200);
    await editor.fill('List four ranked mods');
    await page.getByRole('button', { name: 'Save goal' }).click();
    await expect(page.getByRole('checkbox', { name: /List four ranked mods/ })).toBeVisible();
    await expect(page.getByText('0 of 2 complete')).toBeVisible();

    await page.getByRole('button', { name: 'Remove Prepare Prime sets' }).click();
    await expect(page.getByRole('checkbox', { name: /Prepare Prime sets/ })).toHaveCount(0);
    await expect(page.getByRole('checkbox', { name: /List four ranked mods/ })).toBeVisible();
  }

  await reloadPreview(page);
  await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
  await page.getByRole('button', { name: 'Monthly' }).click();
  await expect(page.getByRole('checkbox', { name: /List four ranked mods/ })).toBeVisible();
  await expect(page.getByRole('checkbox', { name: /Prepare Prime sets/ })).toHaveCount(0);
});

test('monthly goals reorder and keep keyboard focus in the list', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  for (const theme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: theme });
    await page.evaluate(() => localStorage.removeItem('routine-checklist'));
    await reloadPreview(page);
    await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
    await page.getByRole('button', { name: 'Monthly' }).click();
    const add = page.getByLabel('Add a monthly goal');
    for (const text of ['First goal', 'Second goal', 'Third goal']) {
      await add.fill(text);
      await page.getByRole('button', { name: 'Add goal' }).click();
    }
    const titles = page.locator('.checklist-items .task-copy strong');
    await expect(page.getByRole('button', { name: 'Move First goal up' })).toBeDisabled();
    await expect(page.getByRole('button', { name: 'Move Third goal down' })).toBeDisabled();

    await page.getByRole('button', { name: 'Move Third goal up' }).click();
    await expect(titles).toHaveText(['First goal', 'Third goal', 'Second goal']);
    await expect(page.getByRole('button', { name: 'Move Third goal up' })).toBeFocused();

    await page.getByRole('button', { name: 'Move Third goal up' }).click();
    await expect(titles).toHaveText(['Third goal', 'First goal', 'Second goal']);
    await expect(page.getByRole('button', { name: 'Move Third goal down' })).toBeFocused();

    await page.getByRole('button', { name: 'Remove First goal' }).click();
    await expect(page.getByRole('button', { name: 'Remove Second goal' })).toBeFocused();
  }

  await reloadPreview(page);
  await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
  await page.getByRole('button', { name: 'Monthly' }).click();
  await expect(page.locator('.checklist-items .task-copy strong')).toHaveText(['Third goal', 'Second goal']);
});

async function openMonthlyGoals(page: Page, goals: string[]) {
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  await page.evaluate(() => localStorage.removeItem('routine-checklist'));
  await reloadPreview(page);
  await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
  await page.getByRole('button', { name: 'Monthly' }).click();
  const add = page.getByLabel('Add a monthly goal');
  for (const text of goals) {
    await add.fill(text);
    await page.getByRole('button', { name: 'Add goal' }).click();
  }
}

test('monthly goals expose a drag handle and keep it on the title line', async ({ page }) => {
  await openMonthlyGoals(page, ['First goal', 'Second goal', 'Third goal']);
  const handles = page.locator('[data-drag-handle]');
  const firstRow = page.locator('.checklist-items li').first();
  await expect(handles).toHaveCount(3);
  expect(await handles.first().getAttribute('draggable')).toBe('true');
  expect(await firstRow.getAttribute('draggable')).toBeNull();
  expect(await page.getByRole('checkbox', { name: /First goal/ }).getAttribute('draggable')).toBeNull();

  // Native dragging cannot be automated in WebKit (microsoft/playwright#31539),
  // so the wiring is asserted on every engine and the geometry reorder below
  // runs where the browser can actually be driven.
  await handles.first().evaluate(element => element.dispatchEvent(new Event('dragstart', { bubbles: true })));
  await expect(firstRow).toHaveClass(/dragging/);
  await handles.first().evaluate(element => element.dispatchEvent(new Event('dragend', { bubbles: true })));
  await expect(firstRow).not.toHaveClass(/dragging/);

  await page.setViewportSize({ width: 360, height: 760 });
  const handleBox = await handles.first().boundingBox();
  const titleBox = await page.locator('.checklist-items .task-copy strong').first().boundingBox();
  expect(handleBox!.y).toBeLessThan(titleBox!.y + titleBox!.height);
  expect(titleBox!.y).toBeLessThan(handleBox!.y + handleBox!.height);
});

test('monthly goals can be dragged by their handle to a new position', async ({ page, browserName }) => {
  test.skip(browserName !== 'chromium', 'Playwright cannot drive native HTML5 drag in WebKit (microsoft/playwright#31539)');
  await openMonthlyGoals(page, ['First goal', 'Second goal', 'Third goal']);
  const titles = page.locator('.checklist-items .task-copy strong');
  const handles = page.locator('[data-drag-handle]');
  const rows = page.locator('.checklist-items li');

  await handles.nth(2).dragTo(rows.nth(0), { targetPosition: { x: 40, y: 6 } });
  await expect(titles).toHaveText(['Third goal', 'First goal', 'Second goal']);

  await handles.nth(0).dragTo(rows.nth(2), { targetPosition: { x: 40, y: 60 } });
  await expect(titles).toHaveText(['First goal', 'Second goal', 'Third goal']);

  await reloadPreview(page);
  await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
  await page.getByRole('button', { name: 'Monthly' }).click();
  await expect(titles).toHaveText(['First goal', 'Second goal', 'Third goal']);
});

test('the monthly goal field keeps a control height at narrow widths', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 640 });
  await page.goto('/?preview-desktop&sample');
  await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
  await page.getByRole('button', { name: 'Monthly' }).click();
  const field = page.getByLabel('Add a monthly goal');
  await expect(field).toBeVisible();
  const box = await field.boundingBox();
  expect(box!.height).toBeLessThanOrEqual(48);
  expect(box!.x + box!.width).toBeLessThanOrEqual(360);
});

test('routine progress survives reload and failed persistence stays retryable', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  await page.evaluate(() => localStorage.clear());
  await reloadPreview(page);
  await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
  const tribute = page.getByRole('checkbox', { name: /Claim the Daily Tribute/ });
  await tribute.check();
  await expect.poll(() => page.evaluate(() => localStorage.getItem('routine-checklist'))).toContain('login-tribute');
  await reloadPreview(page);
  await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
  await expect(tribute).toBeChecked();

  await page.evaluate(() => {
    (window as unknown as { originalStorageSetItem: typeof Storage.prototype.setItem }).originalStorageSetItem = Storage.prototype.setItem;
    Storage.prototype.setItem = () => { throw new DOMException('Storage disabled'); };
  });
  await tribute.uncheck();
  await expect(page.getByRole('alert')).toContainText('Progress is only saved in this open view');
  await page.evaluate(() => {
    Storage.prototype.setItem = (window as unknown as { originalStorageSetItem: typeof Storage.prototype.setItem }).originalStorageSetItem;
  });
  await page.getByRole('button', { name: 'Retry saving' }).click();
  await expect(page.getByRole('alert')).toHaveCount(0);
  await reloadPreview(page);
  await page.locator('.sidebar').getByRole('button', { name: /^Routines/ }).click();
  await expect(tribute).not.toBeChecked();
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} Baro arrival notice opens the shared native value board`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.clock.setFixedTime(new Date(baroFixture.now));
    await page.route('**/market.json', route => route.fulfill({ json: { ...baseMarket, ...baroFixture.market } }));
    await page.goto('/?preview-desktop&sample');
    await previewShell(page);
    await page.evaluate(notice => {
      const runtime = window as unknown as { __TAURI__: { core: { invoke: (cmd: string, args?: unknown) => Promise<unknown> } }; __TAURI_INTERNALS__: { invoke: (cmd: string, args?: unknown) => Promise<unknown> } };
      const original = runtime.__TAURI__.core.invoke;
      const invoke = (cmd: string, args?: unknown) => cmd === 'list_notifications' ? Promise.resolve([{ id: 7, category: 'baro', title: "Baro Ki'Teer is here", body: notice.expected_body, content: notice.expected_content, target: 'baro', created_at: Date.now() / 1000, read: false, delivery: 'sent' }]) : original(cmd, args);
      runtime.__TAURI__.core.invoke = invoke;
      runtime.__TAURI_INTERNALS__.invoke = invoke;
    }, baroFixture);
    await page.locator('.sidebar').getByRole('button', { name: /^Notifications/ }).click();
    const body = page.locator('.notification-entry .entry-content');
    await expect(body).toContainText('Primed Flow');
    await expect(body).toContainText('28.6 plat per 100 ducats');
    await expect(body.locator('.yield-strip')).toContainText('180d');
    await expect(body).toContainText('Arrival can depress prices; resale is not guaranteed.');
    for (const width of [1440, 768, 320]) {
      await page.setViewportSize({ width, height: 480 });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      await body.scrollIntoViewIfNeeded();
      await page.screenshot({ path: testInfo.outputPath(`baro-notice-${theme}-${width}.png`) });
    }
    await page.getByRole('button', { name: 'Open Baro and ducat planner' }).click();
    const board = page.locator('.board');
    const priced = board.getByRole('row', { name: /Primed Flow/ });
    await expect(priced).toContainText('100p');
    await expect(priced).toContainText('28.6p');
    await expect(priced).toContainText('buy · hold');
    await expect(page.locator('.baro-detail')).toContainText('180d');
    await expect(page.locator('.baro-detail')).toContainText('4');
    for (const width of [320, 768, 1440]) {
      await page.setViewportSize({ width, height: 480 });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      await board.locator('.scroll').scrollIntoViewIfNeeded();
      await board.locator('.scroll').evaluate(element => { element.scrollLeft = element.scrollWidth; });
      await page.screenshot({ path: testInfo.outputPath(`baro-board-${theme}-${width}.png`) });
    }
  });
}

test('Baro inventory valuation retries when its view is reopened', async ({ page }) => {
  await page.clock.setFixedTime(new Date(baroFixture.now));
  await page.route('**/market.json', route => route.fulfill({ json: { ...baseMarket, ...baroFixture.market } }));
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  await page.evaluate(() => {
    const runtime = window as unknown as { __TAURI__: { core: { invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> } }; __TAURI_INTERNALS__: { invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> } };
    const original = runtime.__TAURI__.core.invoke;
    let refuse = true;
    const invoke = (cmd: string, args?: Record<string, unknown>) => {
      const request = args?.request as { operation?: string; input?: { owned?: unknown } } | undefined;
      if (refuse && cmd === 'evaluate_domain' && request?.operation === 'baro_value' && request.input?.owned) {
        refuse = false;
        return Promise.reject('Inventory valuation unavailable');
      }
      return original(cmd, args);
    };
    runtime.__TAURI__.core.invoke = invoke;
    runtime.__TAURI_INTERNALS__.invoke = invoke;
  });
  await page.locator('.sidebar').getByRole('button', { name: /^Baro/ }).click();
  await expect(page.locator('.baro-detail')).toContainText('Reopen Baro to retry');
  // The fixture's market names no Pyrana Prime parts, so the sample's set
  // listing leaves listing unchecked and the view reads as estimates.
  await page.locator('.sidebar').getByRole('button', { name: /^(Sell|Opportunities)/ }).click();
  await page.locator('.sidebar').getByRole('button', { name: /^Baro/ }).click();
  await expect(page.locator('.baro-detail')).toContainText('180d');
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} the folded market data opens one panel at a time, by button or link`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/');
    const drift = page.getByRole('button', { name: 'Meta drift' });
    const dispositions = page.getByRole('button', { name: 'Riven dispositions' });
    await expect(drift).toHaveAttribute('aria-expanded', 'false');
    await drift.press('Enter');
    await expect(page.getByTestId('meta-drift')).toBeVisible();
    await dispositions.press('Enter');
    await expect(page.getByTestId('dispo-changes')).toBeVisible();
    await expect(page.getByTestId('meta-drift')).toHaveCount(0);
    for (const [width, height] of [[320, 480], [1200, 480], [1920, 900]]) {
      await page.setViewportSize({ width, height });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1)).toBe(true);
    }
    // The link still works after the panel it opened was closed again.
    const link = page.getByRole('link', { name: 'See the full calendar' });
    for (let i = 0; i < 2; i++) {
      await link.click();
      await expect(page.locator('#calendar')).toBeInViewport();
      await page.getByRole('button', { name: 'Full calendar' }).click();
      await expect(page.locator('#calendar')).toHaveCount(0);
    }
  });

  test(`${theme} account deep link focuses Settings after a prior visit`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample');
    const sidebar = page.locator('.sidebar');
    await sidebar.getByRole('button', { name: /^Settings/ }).click();
    await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
    await sidebar.getByRole('button', { name: /^Sell/ }).click();
    await page.locator('.statusbar .presence .trigger').click();
    await page.locator('#presence-menu').getByRole('button', { name: 'Presence settings →' }).click();
    const account = page.locator('#settings-account');
    await expect(account).toBeFocused();
    for (const [width, height] of [[320, 480], [1200, 480], [1920, 900]]) {
      await page.setViewportSize({ width, height });
      await account.scrollIntoViewIfNeeded();
      await expect(account).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1)).toBe(true);
      await page.screenshot({ path: testInfo.outputPath(`account-${theme}-${width}.png`) });
    }
  });
}

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} returning to a view restores its workspace scroll`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme });
    for (const width of [1200, 320, 1920]) {
      await page.setViewportSize({ width, height: 480 });
      await page.goto('/?preview-desktop&sample');
      const sidebar = page.locator('.sidebar');
      await sidebar.getByRole('button', { name: /^Settings/ }).click();
      const main = page.locator('main.workspace');
      await expect(page.locator('#settings-account')).toBeAttached();
      const setScroll = (top: number) => main.evaluate((element, top) => {
        (getComputedStyle(element).overflowY === 'auto' ? element : window).scrollTo({ top, behavior: 'instant' });
      }, top);
      const position = () => main.evaluate(element => getComputedStyle(element).overflowY === 'auto' ? element.scrollTop : window.scrollY);
      await setScroll(300);
      await expect.poll(position).toBe(300);
      // On narrow layouts the sidebar is above the page. Invoke navigation
      // without Playwright scrolling to it and changing the position under test.
      const changeView = async (name: string) => {
        const button = sidebar.getByRole('button', { name: new RegExp('^' + name) });
        if (width <= 900) await button.evaluate(element => (element as HTMLButtonElement).click());
        else await button.click();
      };
      await changeView('Sell');
      await expect(page.getByRole('button', { name: 'List on WFM', exact: true })).toBeEnabled();
      await setScroll(40);
      await expect.poll(position).toBe(40);
      await changeView('Settings');
      await expect.poll(position).toBe(300);
    }
  });
}

for (const sample of ['sample', 'first-run', 'sample=loading']) {
  test(`desktop mode marker survives workspace and first-run states: ${sample}`, async ({ page }) => {
    await page.goto(sample === 'first-run' ? '/?preview-desktop' : `/?preview-desktop&${sample}`);
    await expect(page.getByTestId('desktop-mode')).toBeVisible();
    if (sample === 'sample') {
      await expect(page.locator('main.workspace')).toBeVisible();
      await expect(page.getByRole('button', { name: 'List on WFM', exact: true })).toBeEnabled();
      await expect(page.getByTestId('desktop-mode')).toBeVisible();
    } else if (sample === 'first-run') {
      await expect(page.locator('main.landing')).toBeVisible();
      await expect(page.getByTestId('desktop-mode')).toBeVisible();
    }
  });
}

test('riven bands draw the median inside their min-max range on one shared scale', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await page.locator('.sidebar').getByRole('button', { name: /^Rivens/ }).click();
  const bands = page.locator('.band');
  // The range itself is DE's weekly data from the snapshot.
  await expect(bands.first()).toContainText(/\d[\d,]*–\d[\d,]*p/);
  for (const band of await bands.all()) {
    const span = (await band.locator('.range .span').boundingBox())!;
    const mid = (await band.locator('.range .mid').boundingBox())!;
    const centre = mid.x + mid.width / 2;
    expect(centre).toBeGreaterThanOrEqual(span.x - 1);
    expect(centre).toBeLessThanOrEqual(span.x + span.width + 1);
  }
  // The higher median sits further right on the shared scale, whatever the
  // row order (the list leads with the best verdict, not the highest price).
  const ticks = await page.locator('tbody tr').evaluateAll(rows => rows.flatMap(row => {
    const median = row.querySelector('.median')?.textContent ?? '';
    const tick = row.querySelector('.range .mid');
    return tick ? [{ median: Number(median.replace(/\D/g, '')), x: tick.getBoundingClientRect().x }] : [];
  }));
  const low = ticks.reduce((a, b) => (b.median < a.median ? b : a));
  const high = ticks.reduce((a, b) => (b.median > a.median ? b : a));
  expect(high.median).toBeGreaterThan(low.median);
  expect(high.x).toBeGreaterThan(low.x);
});

for (const lang of ['en', 'es', 'ru', 'uk', 'ja', 'ko', 'zh-hans', 'zh-hant', 'pseudo']) {
  test(`Rivens headers show whole words: ${lang}`, async ({ page }) => {
    for (const width of [1920, 1360, 1200, 1080, 960]) {
      await page.setViewportSize({ width, height: 880 });
      await page.goto(`/?preview-desktop&sample&lang=${lang}`);
      // By place, since the name is translated.
      await page.locator('.sidebar button.nav-item').nth(4).click();
      const heads = page.getByTestId('rivens-view').locator('thead th:visible');
      await expect(heads.first()).toBeVisible();
      await page.evaluate(() => document.fonts.ready);
      const cut = await heads.evaluateAll(all => all.flatMap(th => {
        const text = document.createRange();
        text.selectNodeContents(th);
        const label = text.getBoundingClientRect(), cell = th.getBoundingClientRect(), style = getComputedStyle(th);
        // Tracking adds a blank after the last letter; it is not the label.
        const tracking = parseFloat(style.letterSpacing) || 0;
        // A word on two lines has two boxes at different heights.
        const node = th.firstChild!, words = [...th.textContent!.matchAll(/\S+/g)];
        const split = words.some(word => {
          text.setStart(node, word.index); text.setEnd(node, word.index + word[0].length);
          return new Set([...text.getClientRects()].map(r => Math.round(r.top))).size > 1;
        });
        return split || label.left < cell.left + parseFloat(style.paddingLeft) - 0.5
          || label.right - tracking > cell.right - parseFloat(style.paddingRight) + 0.5
          || th.scrollHeight > th.clientHeight + 1
          ? [`${th.textContent} ${Math.round(label.width)} in ${Math.round(cell.width)}`] : [];
      }));
      expect(cut, `${lang} at ${width}px`).toEqual([]);
      expect(await overflowingTables(page), `${lang} at ${width}px`).toEqual([]);
    }
  });
}

test('column groups draw one straight line from header to last row, and the pointer lights its column', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await page.locator('.sidebar').getByRole('button', { name: /^Rivens/ }).click();
  const table = page.getByTestId('rivens-view').locator('table');
  await expect(table.locator('tbody tr').first()).toBeVisible();
  const columns = await table.evaluate((t) => {
    const heads = [...t.querySelectorAll('thead th')];
    return heads.flatMap((th, i) => (th.hasAttribute('data-group') ? [i] : [])).map((i) => {
      const lefts = [...t.querySelectorAll('tr')]
        .filter((r) => r.children.length === heads.length)
        .map((r) => {
          const cell = r.children[i] as HTMLElement;
          return { left: Math.round(cell.getBoundingClientRect().left), border: getComputedStyle(cell).borderLeftWidth };
        });
      return lefts;
    });
  });
  expect(columns.length).toBeGreaterThan(2);
  for (const cells of columns) {
    expect(new Set(cells.map((c) => c.left)).size, 'every cell in a group column starts at the same x').toBe(1);
    expect(cells.every((c) => c.border === '1px'), 'every cell carries the group line').toBe(true);
  }
  const verdictHead = table.locator('thead th[data-key]');
  await expect(verdictHead).toHaveCount(1);
  await table.locator('tbody tr').first().locator('td').nth(3).hover();
  await expect(table.locator('thead th').nth(3)).toHaveAttribute('data-hot', '');
  await expect(table.locator('thead th[data-hot]')).toHaveCount(1);
});

test('the offer check draws each mark beside its own label, in price order, at any width', async ({ page }) => {
  for (const width of [1920, 1200, 600, 320]) {
    await page.setViewportSize({ width, height: 880 });
    await page.goto('/?preview-desktop&sample');
    await page.locator('.sidebar').getByRole('button', { name: /^Rivens/ }).click();
    // The sample's sellable Acceltra, which players sell for a median of 260p.
    await page.getByRole('button', { name: /^Check offer / }).first().click();
    const check = page.getByTestId('offer-check');
    const scale = check.getByTestId('offer-scale');
    const mark = async (selector: string, row = 0) => {
      const box = (await scale.locator(selector).nth(row).boundingBox())!;
      return box.x + box.width / 2;
    };
    await check.getByRole('spinbutton').fill('200');
    await expect(scale.locator('.you')).toBeVisible();
    const median = Number((await scale.locator('.value').first().textContent())!.match(/median ([\d,]+)p/)![1]!.replace(',', ''));
    expect(median).toBeLessThan(200);
    expect(await mark('.mid'), `DE's median is left of the offer at ${width}px`).toBeLessThan(await mark('.you'));
    expect(await mark('.you'), `the offer is left of the players' median at ${width}px`).toBeLessThan(await mark('.mid', 1));
    await expect(check.getByTestId('offer-answer')).toContainText('it may sell for more');
    await expect(check.getByTestId('offer-players')).toContainText('reported a median of 260p for Sellable rolls');
    // No label runs into another or out of the window.
    const boxes = await scale.locator('.name, .value').evaluateAll(all => all.map(el => {
      const r = el.getBoundingClientRect();
      return { left: r.left, right: r.right, top: r.top, bottom: r.bottom };
    }));
    boxes.forEach((a, i) => {
      expect(a.right, `label ${i} at ${width}px`).toBeLessThanOrEqual(width);
      for (const b of boxes.slice(i + 1)) {
        expect(a.right <= b.left + 0.5 || b.right <= a.left + 0.5 || a.bottom <= b.top + 0.5 || b.bottom <= a.top + 0.5, `labels overlap at ${width}px`).toBe(true);
      }
    });
    // An offer off the scale stays on it.
    await check.getByRole('spinbutton').fill('250000');
    const bar = (await scale.locator('.bar').last().boundingBox())!;
    expect(Math.abs(await mark('.you') - (bar.x + bar.width))).toBeLessThan(2);
  }
});

test('Sell filters popover closes on Escape and returns focus to its trigger', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await previewShell(page);
  const summary = page.locator('.filter-disclosure > summary');
  await summary.click();
  const panel = page.locator('.filters-panel');
  await expect(panel).toBeVisible();
  await expect(panel.locator('.filters-head .filters-title')).toHaveText(/^filters$/i);
  await expect(panel.getByRole('button', { name: 'Close filters', exact: true })).toBeVisible();
  // An open Select inside the panel consumes its first Escape.
  const type = panel.getByRole('combobox', { name: 'Type', exact: true });
  await type.click();
  await expect(page.getByRole('listbox', { name: 'Type', exact: true })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('listbox', { name: 'Type', exact: true })).toHaveCount(0);
  await expect(panel).toBeVisible();
  await expect(type).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(panel).toBeHidden();
  await expect(summary).toBeFocused();
  // The outlined Close filters button does the same and restores focus too.
  await summary.click();
  await panel.getByRole('button', { name: 'Close filters', exact: true }).click();
  await expect(panel).toBeHidden();
  await expect(summary).toBeFocused();
});

test('the Advice filter works by keyboard on a short window, level with its chips', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 480 });
  await page.goto('/?preview-desktop&sample=large');
  await previewShell(page);
  const advice = page.getByRole('combobox', { name: 'Advice', exact: true });
  const chips = page.locator('.pill-filters .pill-chip');
  expect((await advice.boundingBox())!.height).toBeCloseTo((await chips.first().boundingBox())!.height, 0);
  await advice.focus();
  await page.keyboard.press('Enter');
  const list = page.getByRole('listbox', { name: 'Advice', exact: true });
  const last = list.getByRole('option').last();
  await page.keyboard.press('End');
  await expect(last).toBeInViewport({ ratio: 0.99 });
  // Escape leaves the choice alone; a letter jumps to an answer and Enter picks it.
  await page.keyboard.press('Escape');
  await expect(list).toHaveCount(0);
  await expect(advice).toHaveAttribute('data-value', 'any');
  await page.keyboard.press('r');
  await page.keyboard.press('Enter');
  await expect(advice).toHaveAttribute('data-value', 'reprint');
  await expect(advice).toBeFocused();
  const kept = Number((await advice.locator('.ui-select-current').textContent())!.split(' · ')[1]);
  await expect(page.locator('.wrap.results .count')).toContainText(new RegExp(`^\\s*${kept} rows`));
  // Each chip on offer keeps as many of those rows as it says.
  for (const chip of await chips.all()) {
    const count = Number(await chip.locator('.pill-n').textContent());
    expect(count).toBeGreaterThan(0);
    expect(count).toBeLessThanOrEqual(kept);
  }
  const chip = chips.first();
  const count = await chip.locator('.pill-n').textContent();
  await chip.focus();
  await page.keyboard.press('Space');
  await expect(page.locator('.wrap.results .count')).toContainText(new RegExp(`^\\s*${count} rows?`));
});

// A control measured against what it sits on: its text on its own fill, its
// fill against its parent's, and its focus outline against what is behind
// the outline (its own fill when drawn inside, the parent's when outside).
async function onRail(control: Locator) {
  return control.evaluate((element) => {
    const canvas = document.createElement('canvas').getContext('2d', { willReadFrequently: true })!;
    const rgb = (value: string) => { canvas.clearRect(0, 0, 1, 1); canvas.fillStyle = value; canvas.fillRect(0, 0, 1, 1); return [...canvas.getImageData(0, 0, 1, 1).data]; };
    const luminance = ([r, g, b]: number[]) => [r, g, b].map(v => v / 255)
      .map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4)
      .reduce((sum, v, i) => sum + v * [.2126, .7152, .0722][i], 0);
    const ratio = (a: number[], b: number[]) => { const x = luminance(a), y = luminance(b); return (Math.max(x, y) + .05) / (Math.min(x, y) + .05); };
    const fillOf = (node: Element | null) => {
      for (; node; node = node.parentElement) { const colour = rgb(getComputedStyle(node).backgroundColor); if (colour[3] > 128) return colour; }
      return [255, 255, 255, 255];
    };
    const style = getComputedStyle(element);
    const fill = fillOf(element), rail = fillOf(element.parentElement);
    const behind = parseFloat(style.outlineOffset) < 0 ? fill : rail;
    return {
      text: ratio(rgb(style.color), fill),
      fill: fill.join(),
      fillVsRail: ratio(fill, rail),
      outline: style.outlineStyle === 'none' || parseFloat(style.outlineWidth) === 0 ? 1 : ratio(rgb(style.outlineColor), behind),
    };
  });
}

for (const scheme of ['light', 'dark'] as const) {
  test(`${scheme} controls on title rails stay readable on hover and focus, and the controller cursor is never a fill`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme, reducedMotion: 'reduce' });
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto('/?preview-desktop&gaming&sample=session');
    const tab = (name: string) => page.getByRole('tab', { name, exact: true });
    await expect(tab('Sell now')).toHaveAttribute('aria-selected', 'true');
    const away = () => page.mouse.move(1, 790);

    // An unselected tab under the pointer takes the rail's own tint.
    await tab('Rewards').hover();
    let state = await onRail(tab('Rewards'));
    expect(state.text).toBeGreaterThanOrEqual(4.5);
    expect(state.fillVsRail).toBeGreaterThan(1.2);
    // The selected tab is the inversion, and stays so under the pointer.
    await tab('Sell now').hover();
    state = await onRail(tab('Sell now'));
    expect(state.text).toBeGreaterThanOrEqual(4.5);
    expect(state.fillVsRail).toBeGreaterThanOrEqual(3);
    await away();
    // The controller cursor is an outline and never a fill, so it cannot be
    // mistaken for the selected tab: an unselected tab under it stays
    // unfilled, and the selected tab keeps exactly its own fill.
    const selected = await onRail(tab('Sell now'));
    expect(selected.outline).toBe(1);
    await tab('Rewards').focus();
    state = await onRail(tab('Rewards'));
    expect(state.text).toBeGreaterThanOrEqual(4.5);
    expect(state.fillVsRail).toBeLessThan(1.1);
    expect(state.outline).toBeGreaterThanOrEqual(3);
    // Its outline reaches past the tab (offset plus width) but stops short
    // of the selected neighbour's fill, so the two never read as one shape.
    const reach = await tab('Rewards').evaluate((el) => { const s = getComputedStyle(el); return parseFloat(s.outlineOffset) + parseFloat(s.outlineWidth); });
    const [selectedBox, cursorBox] = [(await tab('Sell now').boundingBox())!, (await tab('Rewards').boundingBox())!];
    expect(cursorBox.x - reach - (selectedBox.x + selectedBox.width)).toBeGreaterThanOrEqual(2);
    expect(cursorBox.y - reach).toBeGreaterThanOrEqual(0);
    await tab('Sell now').focus();
    state = await onRail(tab('Sell now'));
    expect(state.fill).toBe(selected.fill);
    expect(state.outline).toBeGreaterThanOrEqual(3);
    // The same cursor on a pick: an outline over the row's own fill.
    const row = page.locator('.gm-pane:not([hidden]) .gm-row').first();
    const rowRest = await onRail(row);
    await row.focus();
    state = await onRail(row);
    expect(state.fill).toBe(rowRest.fill);
    expect(state.outline).toBeGreaterThanOrEqual(3);

    // Opening a section moves the cursor into it, never leaving it on a tab
    // the pad cannot reach.
    await tab('Orders').click();
    const shown = () => page.locator('.gm-pane:not([hidden])').evaluate((pane) => pane.contains(document.activeElement));
    await expect.poll(shown).toBe(true);
    await page.keyboard.press('PageDown');
    await expect(tab('Watches')).toHaveAttribute('aria-selected', 'true');
    await expect.poll(shown).toBe(true);
    // A section with nothing to press puts the cursor on its heading.
    await page.goto('/?preview-desktop&gaming&sample=empty');
    await tab('Orders').click();
    await expect(page.locator('.gm-pane:not([hidden]) h2')).toBeFocused();
    // An Orders issue row under the cursor shows the 6px square.
    await page.goto('/?preview-desktop&gaming&sample=orders-unowned');
    await tab('Orders').click();
    const issue = page.locator('.gm-pane:not([hidden]) .gm-row.issue').first();
    await expect(issue).toBeFocused();
    const square = await issue.evaluate((el) => { const s = getComputedStyle(el, '::after'); return { content: s.content, width: s.width, height: s.height, top: s.top, left: s.left, position: s.position }; });
    expect(square).toMatchObject({ content: '""', width: '6px', height: '6px', position: 'absolute' });
    const rowBox = (await issue.boundingBox())!;
    const squareTop = await issue.evaluate((el) => { const r = el.getBoundingClientRect(); const s = getComputedStyle(el, '::after'); return r.top + parseFloat(s.top) - parseFloat(s.height) / 2; });
    expect(squareTop).toBeGreaterThan(rowBox.y);
    expect(squareTop + 6).toBeLessThan(rowBox.y + rowBox.height);
    // The inset outline covers the row's meaning edge, so the edge moves
    // inside it; a dashed caution edge has to move too, or under the cursor
    // nothing says the fix is uncertain.
    for (const edge of ['action-edge', 'caution-edge']) {
      await issue.evaluate((el, kind) => { el.classList.remove('action-edge', 'caution-edge'); el.classList.add(kind); }, edge);
      await expect(issue).toBeFocused();
      expect(await issue.evaluate((el) => getComputedStyle(el, '::before').left), edge).toBe('3px');
    }

    await page.setViewportSize({ width: 1360, height: 880 });
    await page.goto('/?preview-desktop&sample=large');
    await previewShell(page);
    await page.getByRole('button', { name: 'List on WFM', exact: true }).click();
    const close = page.getByRole('dialog').getByRole('button', { name: 'Close', exact: true }).first();
    await close.hover();
    state = await onRail(close);
    expect(state.text).toBeGreaterThanOrEqual(4.5);
    expect(state.fillVsRail).toBeGreaterThan(1.2);
    await page.keyboard.press('Escape');

    await page.locator('.sidebar').getByRole('button', { name: 'Calendar', exact: true }).click();
    await page.locator('main').getByRole('button', { name: 'Month', exact: true }).click();
    const previous = page.locator('main .mhead button').first();
    await previous.focus();
    await page.keyboard.press('Tab');
    await page.keyboard.press('Shift+Tab');
    await expect(previous).toBeFocused();
    expect((await onRail(previous)).outline).toBeGreaterThanOrEqual(3);
  });
}
