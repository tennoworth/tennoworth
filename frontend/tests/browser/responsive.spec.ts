import { expect, test, type Locator, type Page } from '@playwright/test';
import { pinSampleMarket } from './sample-market';

const INVENTORY = {
  nativeSnapshotId: 1,
  ts: 1_800_000_000_000,
  invName: 'responsive-audit-inventory-with-an-intentionally-long-filename.json',
  owned: [
    ['pyrana_prime_set', { count: 3, name: 'Pyrana Prime Set', type: 'Weapon', slug: 'pyrana_prime_set', subtype: null, kept_lvl: null, leveled: 0 }],
    ['ivara_prime_neuroptics_blueprint', { count: 4, name: 'Ivara Prime Neuroptics Blueprint', type: 'Warframe', slug: 'ivara_prime_neuroptics_blueprint', subtype: null, kept_lvl: null, leveled: 0 }],
    ['neo_n8_relic', { count: 7, name: 'Neo N8 Relic', type: 'Relic', slug: 'neo_n8_relic', subtype: 'Intact', kept_lvl: null, leveled: 0 }],
  ],
  rivens: [],
};

const SWEEP_WIDTHS = [320, 360, 480, 559, 560, 561, 719, 720, 721, 759, 760, 761, 899, 900, 901, 1200, 1600];
// Sell's view, not the Sell / Wait preset inside it.
const DESKTOP_VIEWS = ['(?:Sell(?! / Wait)|Opportunities)', 'Set picks', 'Baro', 'Routines', 'Meta Drift', 'My orders', 'Price watches', 'Ledger', 'FAQ', 'Settings'];

async function assertDocumentFits(page: Page): Promise<void> {
  const dimensions = await page.evaluate(() => ({
    clientWidth: document.documentElement.clientWidth,
    scrollWidth: document.documentElement.scrollWidth,
  }));
  expect(dimensions.scrollWidth, `document overflowed at ${dimensions.clientWidth}px`).toBeLessThanOrEqual(dimensions.clientWidth + 1);
  const clippedStatus = await page.locator('.statusbar .cell').evaluateAll((cells) =>
    cells.filter(cell => {
      const rect = cell.getBoundingClientRect();
      return rect.left < -1 || rect.right > document.documentElement.clientWidth + 1;
    }).map(cell => cell.textContent?.trim()),
  );
  expect(clippedStatus, 'status information and actions must fit even when the shell hides overflow').toEqual([]);
  expect(await statusSpills(page), 'a status cell must not paint its content over the next cell').toEqual([]);
  const clippedRails = await page.locator('.rail:visible, .summary:visible, .orders .ui-segmented:visible').evaluateAll(elements =>
    elements.filter(element => element.scrollWidth > element.clientWidth + 2 || element.scrollHeight > element.clientHeight + 2)
      .map(element => element.textContent?.trim()),
  );
  expect(clippedRails, 'information rails must not clip their contents').toEqual([]);
  for (const rail of await page.locator('.workspace .rail:visible').all()) {
    const parent = rail.locator('..');
    const railBox = await rail.boundingBox();
    const parentBox = await parent.boundingBox();
    expect(parentBox!.height, 'short windows must not collapse a panel around its heading').toBeGreaterThanOrEqual(railBox!.height);
  }
}

// Cells have min-width: 0 and nothing clips them, so content wider than its
// cell does not overflow the document: it draws over the neighbouring cell.
async function statusSpills(page: Page): Promise<string[]> {
  return page.locator('.statusbar > .cell').evaluateAll((cells) =>
    cells.flatMap((cell) => {
      const right = cell.getBoundingClientRect().right;
      const spill = Math.max(0, ...[...cell.querySelectorAll('*')]
        .filter((child) => !child.closest('.refresh-pop, .more-pop, [role="menu"]'))
        .map((child) => child.getBoundingClientRect())
        .filter((box) => box.width > 0)
        .map((box) => box.right - right));
      return spill > 1 ? [`${cell.textContent?.trim()} (+${Math.round(spill)}px)`] : [];
    }),
  );
}

async function assertReadableTableLabels(page: Page): Promise<void> {
  // A column the fit steps hid is not drawn at all; it is named in the
  // table's fit note instead, and is not a collapsed label.
  const collapsed = await page.locator('table:visible th.l, table:visible td.l, table:visible td.col-name').evaluateAll((cells) =>
    cells
      .filter((cell) => cell.getClientRects().length > 0)
      .map((cell) => ({
        text: (cell.textContent ?? '').trim(),
        width: cell.getBoundingClientRect().width,
      }))
      .filter(({ text, width }) => text.length > 0 && width < 72),
  );
  expect(collapsed, 'a visible table collapsed its label column').toEqual([]);
}

async function assertControlReachable(control: Locator): Promise<void> {
  await control.scrollIntoViewIfNeeded();
  const box = await control.boundingBox();
  expect(box).not.toBeNull();
  expect(box!.width).toBeGreaterThan(0);
  expect(box!.height).toBeGreaterThan(0);
}

async function assertWithinViewport(page: Page, locator: Locator): Promise<void> {
  const box = await locator.boundingBox();
  const viewport = page.viewportSize();
  expect(box).not.toBeNull();
  expect(viewport).not.toBeNull();
  expect(box!.x).toBeGreaterThanOrEqual(-1);
  expect(box!.y).toBeGreaterThanOrEqual(-1);
  expect(box!.x + box!.width).toBeLessThanOrEqual(viewport!.width + 1);
  expect(box!.y + box!.height).toBeLessThanOrEqual(viewport!.height + 1);
}

async function openDesktop(page: Page): Promise<void> {
  await page.addInitScript((snapshot) => {
    localStorage.setItem('last-owned-v2', JSON.stringify(snapshot));
    localStorage.setItem('sell-onboarding-dismissed', '1');
    localStorage.setItem('keep-copies-nudge-dismissed', '1');
  }, INVENTORY);
  await page.goto('/?preview-desktop');
  await expect(page.getByTestId('desktop-first-run')).toHaveCount(0);
  await expect(page.getByTestId('desktop-mode')).toBeVisible();
  await expect(page.locator('.shell')).toBeVisible();
}

test.describe('hosted responsive layout', () => {
  // Holds /market.json until released, so the loading state can be inspected.
  async function holdMarket(page: Page): Promise<() => void> {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => { release = resolve; });
    await page.route('**/market.json', async (route) => { await gate; await route.continue(); });
    return release;
  }

  test('keeps later sections in place while the market loads', async ({ page, browserName }) => {
    await page.addInitScript(() => {
      (window as unknown as { shift: number }).shift = 0;
      try {
        new PerformanceObserver((list) => {
          for (const entry of list.getEntries() as unknown as { value: number; hadRecentInput: boolean }[]) {
            if (!entry.hadRecentInput) (window as unknown as { shift: number }).shift += entry.value;
          }
        }).observe({ type: 'layout-shift', buffered: true });
      } catch { /* WebKit does not report layout shifts */ }
    });
    const release = await holdMarket(page);
    await page.goto('/');
    await expect(page.getByRole('status').filter({ hasText: 'Loading market prices' })).toBeVisible();
    // A refresh used to show Community usage at the top, then drop it ~3000px.
    await expect(page.locator('#community-usage')).toHaveCount(0);
    const footer = await page.locator('.sitefoot').boundingBox();
    expect(footer!.y, 'the footer waits below the fold').toBeGreaterThanOrEqual(page.viewportSize()!.height);
    release();
    await expect(page.getByTestId('market-browser')).toBeVisible();
    await expect(page.locator('#community-usage')).toBeVisible();
    if (browserName === 'chromium') {
      expect(await page.evaluate(() => (window as unknown as { shift: number }).shift), 'cumulative layout shift').toBeLessThan(0.1);
    }
  });

  test('lands a deep link on its section once the market arrives', async ({ page }) => {
    const release = await holdMarket(page);
    await page.goto('/#trust');
    await expect(page.getByRole('status').filter({ hasText: 'Loading market prices' })).toBeVisible();
    release();
    await expect(page.locator('#trust')).toBeInViewport();
  });

  test('reflows continuously without losing table labels', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByTestId('market-browser')).toBeVisible();

    for (const width of SWEEP_WIDTHS) {
      await page.setViewportSize({ width, height: width <= 560 ? 480 : 800 });
      await assertDocumentFits(page);
      await assertReadableTableLabels(page);
    }
  });

  test('search results fit a phone by hiding ranked columns, and say which', async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 480 });
    await page.goto('/');
    await expect(page.getByTestId('market-browser')).toBeVisible();
    await page.getByRole('textbox', { name: 'Search items' }).fill('prime');
    await expect(page.locator('.lookup .results')).toBeVisible();
    await assertDocumentFits(page);
    await assertReadableTableLabels(page);

    const results = page.getByRole('region', { name: /^Search results table/ });
    await expect(results).toBeVisible();
    expect(await results.evaluate((region) => region.scrollWidth <= region.clientWidth + 1)).toBe(true);
    await expect(results).toHaveAttribute('data-fit-note', /^Hidden to fit this window: .*Trend/);
    // The page's price, Avg, stays beside the change; the book hides before it.
    for (const kept of ['Avg', 'Δ 90d']) await expect(results.getByRole('columnheader', { name: new RegExp(`^${kept}`) })).toBeVisible();
  });

  test('movers show the price on a phone without scrolling the table', async ({ page }) => {
    await page.setViewportSize({ width: 375, height: 800 });
    await page.goto('/');
    for (const name of ['Rising prices table', 'Falling prices table', 'Vaulted items table']) {
      const region = page.getByRole('region', { name: new RegExp(`^${name};`) });
      await region.scrollIntoViewIfNeeded();
      const visible = (await region.boundingBox())!;
      const avg = (await region.getByRole('columnheader', { name: 'Avg', exact: true }).boundingBox())!;
      expect(avg.x + avg.width, `${name} Avg column`).toBeLessThanOrEqual(visible.x + visible.width);
    }
  });
});

test('open editors and disclosures survive resizing in both directions', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await page.locator('.shell').waitFor();
  await page.getByRole('button', { name: 'List on WFM', exact: true }).click();
  const review = page.locator('.modal');
  const quantity = review.locator('tbody input[type="number"]').first();
  // Not the value the review starts at, or a lost edit would still pass.
  const edited = await quantity.inputValue() === '1' ? '2' : '1';
  await quantity.fill(edited);
  for (const [width, height] of [[320, 480], [768, 480], [1200, 480], [901, 700], [320, 480]]) {
    await page.setViewportSize({ width, height });
    await assertWithinViewport(page, review);
    await expect(quantity).toHaveValue(edited);
    expect(await review.locator('.scroll').evaluate(element => element.clientHeight)).toBeGreaterThanOrEqual(80);
    await review.locator('.scroll').evaluate(element => { element.scrollLeft = element.scrollWidth; });
    // A dip the Advice column says to wait on starts unticked, so the sample
    // may send a single listing.
    await review.getByRole('button', { name: /^Send \d+ listings?$/ }).click({ trial: true });
  }
  await review.getByRole('button', { name: 'Cancel' }).click();
  await page.locator('.filter-disclosure > summary').click();
  for (const width of [1200, 901, 561, 320, 768]) {
    await page.setViewportSize({ width, height: 480 });
    const filters = page.locator('.filters-panel');
    await filters.scrollIntoViewIfNeeded();
    await assertWithinViewport(page, filters);
  }
  await page.getByRole('button', { name: 'Close filters' }).click();
  const guideButton = page.getByRole('button', { name: 'Column guide' });
  await guideButton.focus();
  await guideButton.press('Enter');
  const guide = page.getByRole('dialog', { name: 'Column guide' });
  for (const width of [320, 901, 1440]) {
    await page.setViewportSize({ width, height: 480 });
    await assertWithinViewport(page, guide);
    await expect(guide.getByRole('button', { name: 'Close' })).toBeInViewport();
    // A collapsed guide still passes the viewport checks above, so require an
    // entry on screen. Not a gate for the WebKitGTK 2.52 `flex: 1` collapse:
    // Playwright's newer WebKit lays that CSS out correctly, so the desktop
    // probe checks the guide in the system webview instead.
    expect(await guide.locator('dl').evaluate((dl) => dl.clientHeight), 'guide list has usable height').toBeGreaterThan(48);
    await expect(guide.locator('dt').first()).toBeInViewport();
  }
  await guide.getByRole('button', { name: 'Close' }).click();
  await page.locator('.sidebar').getByRole('button', { name: /^Rivens/ }).click();
  await page.getByRole('button', { name: /^Comps / }).first().click();
  await expect(page.getByText('Sample seller')).toBeVisible();
  await expect(page.getByTestId('comps-sample')).toContainText('cheapest buyout');
  await expect(page.getByTestId('comps-sample')).toContainText('listing age is not time-to-sale');
  for (const width of [320, 901, 1440]) {
    await page.setViewportSize({ width, height: 480 });
    await assertDocumentFits(page);
    await expect(page.getByText('Sample seller')).toBeVisible();
    await expect(page.getByTestId('comps-sample')).toBeVisible();
    await expect(page.getByTestId('splice-options')).toContainText('Blast from +Heat and +Cold');
  }
});

test('populated workspaces keep their content through width and height changes', async ({ page }, testInfo) => {
  // Twelve retained views at six sizes, including local table scrolling. Four
  // CI workers sharing four cores stretched it past 90 s, so it gets triple
  // that, like the suite's other longest tests.
  test.setTimeout(270_000);
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  const surfaces = [
    ['Sell', '.col-name'], ['Set picks', '.set-table tbody tr'], ['Relics', '.relic-table tbody tr'],
    ['Rivens', '.weapon'], ['Baro', '.baro-card'], ['Routines', '.routine'],
    ['Meta Drift', '.meta-drift tbody tr'], ['My orders', '.orders tbody tr'],
    ['Price watches', '.watchlist tbody tr'], ['Ledger', '.ledger .trade-history tbody tr'],
    ['FAQ', '.faq'], ['Settings', '.settings'],
  ];
  for (const [view, content] of surfaces) {
    await page.locator('.sidebar').getByRole('button', { name: new RegExp('^' + view) }).click();
    await expect(page.locator(content).first(), view + ' must contain actual content').toBeVisible();
    for (const [width, height] of [[1440, 900], [1024, 480], [901, 600], [768, 480], [320, 480], [1200, 480]]) {
      await page.setViewportSize({ width, height });
      await assertDocumentFits(page);
      await assertReadableTableLabels(page);
      for (const region of await page.locator('main .scroll:visible').all()) {
        await region.evaluate(element => { element.scrollLeft = element.scrollWidth; });
        // The last column drawn: a ranked column hidden to fit has no box.
        const lastCell = region.locator('thead tr').first().locator('th:visible').last();
        if (await lastCell.count()) {
          const cellBox = await lastCell.boundingBox();
          const regionBox = await region.boundingBox();
          expect(cellBox!.x + cellBox!.width, 'last column must be reachable inside its table scroller').toBeLessThanOrEqual(regionBox!.x + regionBox!.width + 1);
        }
        await assertDocumentFits(page);
        await region.evaluate(element => { element.scrollLeft = 0; });
      }
    }
    await page.screenshot({ path: testInfo.outputPath(view.replaceAll(' ', '-') + '.png') });
  }
  expect(errors).toEqual([]);
});

test('enlarged layout keeps status and navigation accessible', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 960 });
  await page.goto('/?preview-desktop&sample');
  await page.locator('.shell').waitFor();
  // CSS zoom exercises enlarged rendering in both engines; it does not emulate
  // the operating system's display scale or the browser's own zoom controls.
  await page.evaluate(() => { document.documentElement.style.zoom = '2'; });
  await assertDocumentFits(page);
  await page.locator('.sidebar').getByRole('button', { name: 'Settings' }).click();
  await expect(page.locator('.settings')).toBeVisible();
  await assertDocumentFits(page);
});

for (const scenario of ['empty', 'error', 'loading']) {
  test('management views render ' + scenario + ' states', async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 480 });
    await page.goto('/?preview-desktop&sample=' + scenario);
    for (const name of ['My orders', 'Price watches', 'Ledger']) {
      await page.locator('.sidebar').getByRole('button', { name }).click();
      await expect(page.locator('main.workspace')).toContainText(
        scenario === 'error' ? /Sample connection failure/ :
        scenario === 'loading' ? /Fetching|Loading your watches|Loading your trades/i : /No active listings|No watches|No trades/i,
      );
      await assertDocumentFits(page);
      // Views stay mounted once visited, so only the pane on screen counts.
      if (scenario === 'loading') await expect(page.locator('main.workspace tbody tr:visible').first()).toBeVisible();
    }
  });
}

test.describe('desktop responsive layout', () => {
  test.beforeEach(async ({ page }) => {
    // The saved inventory's Ivara blueprint must stay listable whatever the
    // refreshed snapshot prices it at, or the review never opens.
    await pinSampleMarket(page);
    await openDesktop(page);
  });

  test('the shell survives the full resize sweep', async ({ page }) => {
    for (const width of SWEEP_WIDTHS) {
      await page.setViewportSize({ width, height: width <= 560 ? 480 : 700 });
      await assertDocumentFits(page);
      await assertReadableTableLabels(page);
    }
  });

  test('a failed scan keeps every status cell inside its own box', async ({ page }) => {
    // The failed-refresh note and the activity result are the widest strip
    // content; Refresh used to paint over the Market cell between them.
    await page.goto('/?preview-desktop&sample');
    await page.locator('.shell').waitFor();
    await page.getByRole('button', { name: 'Refresh ▾', exact: true }).click();
    await page.getByTestId('desktop-scan').click();
    await expect(page.locator('.statusbar .inv')).toContainText('Last refresh failed');
    await expect(page.locator('.statusbar .cell.act')).toContainText('Scan failed');
    for (let width = 901; width <= 1600; width += 50) {
      await page.setViewportSize({ width, height: 700 });
      expect(await statusSpills(page), `status cells spilled at ${width}px`).toEqual([]);
    }
  });

  test('long histories page 100 entries at a time', async ({ page }) => {
    await page.goto('/?preview-desktop&sample=long-history');
    await page.locator('.shell').waitFor();
    const lists = [
      ['Ledger', 'Trade history pages', '.trade-history tbody > tr'],
      ['Rivens', 'Riven pages', 'tbody > tr'],
      ['Notifications', 'Notification pages', '.history > li > ol > li'],
    ] as const;
    for (const [view, pagerName, rowSelector] of lists) {
      await page.locator('.sidebar').getByRole('button', { name: new RegExp(`^${view}`) }).click();
      const pane = page.locator('.view-pane:not([hidden])');
      const pager = pane.getByRole('navigation', { name: pagerName });
      const rows = pane.locator(rowSelector);
      await expect(pager).toContainText('Showing 1–100 of 250');
      await expect(rows).toHaveCount(100);
      // Next from the bottom of a long page lands on the top of the new one.
      await pager.getByRole('button', { name: 'Next ›' }).click();
      await expect(pager).toContainText('Showing 101–200 of 250');
      await expect(rows).toHaveCount(100);
      await expect(rows.first()).toBeInViewport();
      await pager.getByRole('button', { name: 'Next ›' }).click();
      await expect(rows).toHaveCount(50);
      await expect(pager.getByRole('button', { name: 'Next ›' })).toBeDisabled();
      await page.setViewportSize({ width: 320, height: 480 });
      await assertDocumentFits(page);
      await page.setViewportSize({ width: 1280, height: 700 });
    }
  });

  test('all views and the complete navigation remain reachable', async ({ page }) => {
    // One of the suite's longest tests (10-30 s locally). Four CI workers sharing
    // four cores stretched one like it past the default limit, so all get triple.
    test.slow();
    for (const width of [320, 560, 899, 900, 901, 1200]) {
      await page.setViewportSize({ width, height: width <= 560 ? 480 : 700 });
      for (const name of DESKTOP_VIEWS) {
        const button = page.getByRole('button', { name: new RegExp(`^${name}`) });
        await assertControlReachable(button);
        await button.click();
        await assertDocumentFits(page);
        await assertReadableTableLabels(page);
      }
    }
  });

  // The More menu beside it always closed on Escape; Refresh only on an
  // outside click, so a keyboard user had no way out of it.
  test('switching tags leaves the tag being used where it was', async ({ page }) => {
    // Top picks sits above the filters and changes height with every tag; the
    // relic tag leaves no picks at all, which once pulled the line up 230px.
    await page.setViewportSize({ width: 1440, height: 900 });
    // The large sample is the snapshot's first 1500 items, in whatever order
    // the scrape wrote them. Every relic goes first, so the relic tag reaches
    // the line however many relics a refreshed snapshot keeps or where they fall.
    await page.route('**/market.json', async (route) => {
      const response = await route.fetch();
      const market = await response.json() as { items: Record<string, unknown> };
      const keys = Object.keys(market.items);
      const ordered = [...keys.filter(key => key.endsWith('_relic')), ...keys.filter(key => !key.endsWith('_relic'))];
      market.items = Object.fromEntries(ordered.map(key => [key, market.items[key]]));
      await route.fulfill({ response, json: market });
    });
    await page.goto('/?preview-desktop&sample=large');
    const line = page.locator('.tagchips');
    await line.scrollIntoViewIfNeeded();
    const top = async () => (await line.boundingBox())!.y;
    const start = await top();
    for (const tag of ['prime', 'relic', 'warframe', 'relic', 'melee']) {
      const active = line.locator('button.chip[aria-pressed="true"]');
      while (await active.count()) await active.first().click();
      await line.getByRole('button', { name: new RegExp(`^${tag} \\d+$`) }).click();
      // Scrolling lands on whole device pixels, so a fractional Top picks
      // height can leave the line half a pixel off; the regression is 230px.
      await expect.poll(async () => Math.abs(await top() - start), { message: `after ${tag}` }).toBeLessThan(1);
    }
    // In the full list a picked tag stays where it is instead of jumping to the line.
    await page.getByRole('button', { name: /^\+ \d+ more$/ }).click();
    const list = page.locator('#all-tags');
    const axi = list.getByRole('button', { name: /^axi \d+$/ });
    await axi.scrollIntoViewIfNeeded();
    const before = (await axi.boundingBox())!;
    await axi.click();
    await expect(axi).toHaveAttribute('aria-pressed', 'true');
    expect((await axi.boundingBox())!.y).toBeCloseTo(before.y, 0);
    expect((await axi.boundingBox())!.x).toBeCloseTo(before.x, 0);
  });

  test('the status strip keeps its height when the live-order count arrives', async ({ page }) => {
    // The first read of the orders adds "· N live" to the WFM cell, which narrows the scan cell;
    // an unbounded scan name wrapped further and moved everything below.
    await page.setViewportSize({ width: 1440, height: 800 });
    await page.addInitScript(() => {
      let runtime: any;
      const answered = new Promise<void>(resolve => { (window as any).answerOrders = resolve; });
      Object.defineProperty(window, '__TAURI__', {
        configurable: true,
        get: () => runtime,
        set(value) {
          runtime = value;
          const invoke = value.core.invoke;
          value.core.invoke = async (command: string, args: unknown) => { if (command === 'fetch_orders' || command === 'protection_state') await answered; return invoke(command, args); };
        },
      });
    });
    await page.goto('/?preview-desktop&sample');
    const strip = page.locator('header.statusbar');
    await expect(strip).toContainText('Sample inventory');
    await expect(strip).not.toContainText('live');
    const before = (await strip.boundingBox())!.height;
    await page.evaluate(() => (window as any).answerOrders());
    await expect(strip).toContainText('live');
    expect((await strip.boundingBox())!.height).toBe(before);
    await strip.getByRole('button', { name: /^Refresh/ }).click();
    await expect(page.locator('.refresh-pop')).toContainText('Sample inventory with a deliberately long name');
  });

  test('the Refresh menu closes on Escape and returns focus to its trigger', async ({ page }) => {
    const trigger = page.getByRole('button', { name: /^Refresh/ });
    await trigger.click();
    await expect(page.locator('.refresh-pop')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.locator('.refresh-pop')).toHaveCount(0);
    await expect(trigger).toBeFocused();
  });

  test('menus and dialogs stay inside a narrow viewport', async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 480 });

    await page.getByRole('button', { name: /Refresh/ }).click();
    const refreshMenu = page.locator('.refresh-pop');
    await expect(refreshMenu).toBeVisible();
    await assertWithinViewport(page, refreshMenu);
    await page.getByRole('button', { name: 'Export…' }).click();

    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();
    await assertWithinViewport(page, dialog);
    await dialog.getByRole('button', { name: 'Cancel' }).click();

    await page.locator('.statusbar .cell.end').getByRole('button', { name: 'Sign in' }).click();
    const authDialog = page.locator('dialog.cryptobox[open]');
    await expect(authDialog).toBeVisible();
    await assertWithinViewport(page, authDialog);
    await authDialog.getByRole('button', { name: 'Cancel' }).click();

    const filterDisclosure = page.locator('.filter-disclosure > summary');
    await filterDisclosure.click();
    const filters = page.locator('.filters-panel');
    await expect(filters).toBeVisible();
    await assertWithinViewport(page, filters);
    await page.getByRole('button', { name: 'Close filters' }).click();

    await page.evaluate(() => {
      const runtime = globalThis as typeof globalThis & {
        __TAURI__?: { core?: { invoke?: (command: string, args?: Record<string, unknown>) => Promise<unknown> } };
        __TAURI_INTERNALS__?: { invoke?: (command: string, args?: Record<string, unknown>) => Promise<unknown> };
      };
      const original = runtime.__TAURI__?.core?.invoke;
      if (!original || !runtime.__TAURI__?.core || !runtime.__TAURI_INTERNALS__) return;
      const unlocked = (command: string, args?: Record<string, unknown>) =>
        command === 'wfm_auth_status'
          ? Promise.resolve({ logged_in: true, unlocked: true })
          : original(command, args);
      runtime.__TAURI__.core.invoke = unlocked;
      runtime.__TAURI_INTERNALS__.invoke = unlocked;
    });
    // The label still names the signed-out step; the check reads the session again.
    await page.getByRole('button', { name: 'Sign in to warframe.market', exact: true }).click();
    await page.getByRole('button', { name: 'List on WFM', exact: true }).click();
    const review = page.locator('.modal');
    await expect(review).toBeVisible();
    await assertWithinViewport(page, review);
    const reviewScroll = review.locator('.scroll');
    expect(await reviewScroll.evaluate((region) => region.scrollWidth > region.clientWidth)).toBe(true);
    expect(await reviewScroll.evaluate((region) => region.clientHeight)).toBeGreaterThanOrEqual(80);
    expect(await review.locator('tbody tr').first().locator('td').nth(1).evaluate((cell) => cell.getBoundingClientRect().width)).toBeGreaterThanOrEqual(72);
    await assertDocumentFits(page);
  });
});
