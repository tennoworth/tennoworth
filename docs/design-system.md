# TennoWorth design system

Version 1: the agreed visual and interaction contract for the desktop app and
hosted informational site. Preserve this identity when extending or fixing UI.
This document defines the standard; it does not certify that every existing
screen already meets every accessibility target. Shared foundations, migrated
screen patterns, and a development-only living styleguide are backed by source
and browser checks. Native Windows display verification remains a separate gate.

## Start here

Before changing markup, styles, layout, or interaction states:

1. Read this reference and inspect the affected surface in the running app.
2. Identify the existing tokens and patterns that apply. Reuse them before
   adding a new variant.
3. Preserve feature behavior, meaningful information, and unfinished edits.
4. Verify the changed surface in both themes and at narrow, short, and wide
   sizes. Include the affected failure and interaction states.
5. Update this reference when intentionally extending the system. Record the
   scope and reason for any exception; an existing inconsistency is not a
   precedent for another one.

The product-specific direction here takes precedence over generic aesthetic
suggestions. A feature specification owns business behavior; this reference
owns its presentation. Resolve conflicts explicitly rather than silently
changing either contract.

## Identity and hierarchy

TennoWorth is a precise, understated companion: glance, decide, return to
Warframe. Reduce decision time, not increase time spent managing the app.

- Preserve the warm paper-and-ink light theme and warm charcoal/brown-black
  dark theme. Both are first-class; neither is a cosmetic afterthought.
- Use compact analytical layouts, square edges, faded secondary dividers,
  and restrained filled title rails. Avoid ornamental card grids, rounded
  pills, decorative gradients and glows. Motion follows [Motion](#motion):
  ink that travels, draws or stamps, never bounce, blur or parallax.
- Depth is a flat offset: outer windows (panels, dialogs, menus) cast a 6px
  `--shadow-offset` shadow down and right, with no blur. A panel nested in
  another stays flat. A filled square is the one marker shape: it leads view
  and rail titles, the active nav item and the hovered or focused row.
- Give each task surface a clear heading, relevant context, and an obvious
  primary action. Use filled emphasis selectively; secondary actions are
  quieter but remain legible and discoverable.
- Information outranks decoration. Names, prices, quantities, uncertainty,
  warnings, and consequential actions must not disappear to preserve a layout.
- The hosted site may use more introductory space, but shares the typography,
  palette, and component language. Do not expose desktop-only operations there.

## Tokens and typography

[app.css](../frontend/src/app.css) is the source of runtime token values and
theme overrides. [theme.ts](../frontend/src/ui/theme.ts) owns theme selection.
Do not maintain another palette or duplicate numeric token values in examples.
The active look is `yorha`; the resolved modes are `light` and `dark`.

| Role | Existing tokens | Usage |
|---|---|---|
| Surfaces | `--bg`, `--panel`, `--panel-2` | Page, panel, and secondary surface |
| Text | `--fg`, `--muted` | Primary and supporting readable content |
| Decoration | `--faint`, `--hairline`, `--dot`, `--snow`, `--grid`, `--hatch` | Nonessential ornament only; `--faint` never colours readable text, missing-data dashes included |
| Boundaries | `--border`, `--rule`, `--rule-ink`, `--hairline` | Solid outer outlines in `--border`; inner dividers are a solid, faded line (`1px var(--rule) var(--hairline)`, or `var(--rule-ink)` where the default look wants the outline colour). A free-standing rule (no box to border) is a 1px background, which WebKit snaps to whole pixels. Dotted and dashed are kept for meaning, never separation: disabled controls, fact tags, estimated dates, add actions and data guides |
| Emphasis | `--accent`, `--on-accent`, `--ink-bar`, `--on-ink`, `--on-ink-muted` | Use matching foreground/background pairs |
| Title rails | `--rail-bg`, `--rail-fg`, `--rail-muted`, `--rail-edge`, `--rail-hover` | Panel, card, FAQ and dialog title rails. Light: the ink bar. Dark: a raised `--panel-2` band under a 2px rag rule, because the ink fill is reserved for selected state. `--rail-hover` is the hover fill of a control on a rail |
| Row interaction | `--row-selected`, `--row-selected-hover` | Restrained selected-table fills; hover preserves selection, focus adds an outline |
| Meaning | `--good`, `--warn`, `--bad`, `--vault`, `--routine` | One meaning each (see One meaning per colour), then vaulted status and the player's own routines on the Calendar; not decoration |
| Type | `--font-ui`, `--font-body`, `--font-mono` | Headings/labels, reading, numeric/technical data |
| Type scale | `--text-caption`, `--text-control`, `--text-body`, `--text-section`, `--text-heading`, `--text-dialog-title`, `--text-metric`, `--text-metric-lg`, `--text-statement`, `--leading-body`, `--leading-control` | Shared text roles and line heights; extend centrally rather than per panel |
| Rhythm | `--s1` through `--s6`, `--inset`, `--gutter`, `--stack`, `--cell` | Shared spacing and contextual insets |
| Density | `--ctl-xs`, `--ctl`, `--ctl-lg`, `--row`, `--row-cf`, `--head`, `--rail`, `--bar`, `--strip` | Baseline sizes, not clipping constraints |
| Shape and layering | `--radius-*`, `--shadow-offset`, `--shadow-pop`, `--scrim` | Square active-theme shapes and restrained overlay separation |
| Stacking | `--layer-chrome`, `--layer-menu`, `--layer-popover`, `--layer-modal`, `--layer-toast` | Header, menus, floating panels, review overlays, and notifications |

### One meaning per colour

Each status hue means one thing everywhere, so a player who has learned it once
can trust it on every screen.

| Colour | Token | Means only | For example |
|---|---|---|---|
| Green | `--good` | Worth acting on, or money gained | Sell now, a watch that hit, a sale's plat, a send that worked, keep rules applied |
| Amber | `--warn` | Don't fully trust this | Old or cached prices, estimates, incomplete data |
| Red | `--bad` | Something broke | Errors, failed sends, invalid values, blocked rows |
| Ink | `--fg`, `--muted` | Everything else | Price direction, purchases and costs, ducats, plain notices, action edges, categories, limits and shortfalls (no trades left, the watch cap, ducats short) |

- Colour is never alone: a word, a sign or a shape always carries the meaning,
  and the hue repeats it.
- Caution is dashed as well as amber. Wherever `--warn` draws an edge, border,
  outline or underline (warn-toned notices, caution tags and chips, a field
  with a caution), the line is dashed, as estimated Calendar dates already are.
  An element that owns a left border dashes it; one whose text or row rule
  must not move takes the shared `.caution-edge`, which draws the dashed edge
  over its left side without taking width. An inset shadow cannot be dashed,
  so amber never draws one.
- Direction is ink. Which way a price, share, count or disposition moved is
  shown by ▲▼ and signs in ink; a move is not a verdict. A purchase is `−20p`
  in ink, never red.
- The action edge is ink. A banner or row that offers a next step (an update,
  a price-watch hit, a new scan, the tray hint, going online, a listing to
  fix) takes a solid `--fg` edge (`.action-banner`, or `.action-edge` where
  the row's text must not move), not amber. Counts of things to fix (the
  Orders badge, Needs fixing, the Issues filter, the health chips) are ink
  with weight; a fix verdict the app cannot vouch for, and a drift read off
  the snapshot, keep the dashed amber.
- Ducats are ink: the column, unit or word says ducats. `--vault` and
  `--routine` mark categories, never status, and Calendar kinds use ink tones
  and those two hues; several share a tone, so a kind is named in words
  wherever it is drawn.
- "Slow to sell" is the one liquidity label, for an item with under 5 sales in
  48 hours (`sell_priority::slow_to_sell`). It is a fact, not a caution: about
  four items in ten carry it, so it is muted text and never amber.
  `ui/SlowToSell.svelte` draws it as a quiet line under a sales figure, or as a
  dotted tag where no figure shows (Top picks, My orders, a Sell intact decision
  in Relics); Baro's verdict tag
  and Trade Session's reason use the same words. Its explanation gives the
  item's own sales and what to expect. The Played column shortens it to "slow";
  its "niche" means few players used an item that does sell, and a prime
  released during the usage year gets no word for a low share. A Set picks row
  that lists several parts says "slowest part" and names it, and a Top pick
  says why it is one all the same. Twenty sellers at almost one price is a
  separate fact, and mostly about items that sell fast, so it is no tag: it is
  said beside the price the player sets, where it can change what they do
  (listing review and My orders, below).
- `design-system.test.ts` fails on a solid amber edge (the dash must end up
  on every side the amber is drawn, read in declaration order), an amber inset
  shadow, an amber underline that is not dashed, an amber fill with no dashed
  outline, `--warn` handed to a custom property, a coloured direction class,
  or `--ducat`.

- TennoWorth Sans Condensed (`--font-ui`) is for headings and short labels. Uppercase and
  tracking stay limited to short labels, not paragraphs or long item names.
- TennoWorth Sans (`--font-body`) is for names, explanations, instructions, and
  other reading. TennoWorth Mono (`--font-mono`) is for numerals, units attached
  to numerals, IDs and hashes, and keyboard shortcuts only; status words use
  `--font-ui` and sentences use `--font-body`, even inside a mono table cell.
  Align comparable numeric columns consistently and keep units clear.
- The faces are cut from IBM Plex and carry our name, because its licence keeps
  "Plex" for unmodified files.
- Sans and Sans Condensed are one variable file at two widths, and Mono is
  another; each has a Latin, an extended Latin and a Cyrillic part, so Polish,
  Turkish, Russian and Ukrainian are drawn in Plex like English.
  `fonts.spec.ts` fails when a translation uses a character none of them has.
  Japanese, Korean and Chinese name their own system faces (`--font-script`,
  keyed on `:lang`), because the same character is drawn differently in each.
- Until Plex loads, `--font-body` and `--font-ui` draw with "TennoWorth Sans
  Fallback" and "TennoWorth Sans Condensed Fallback": local Arial or Liberation
  Sans scaled to Plex's measured width (102.7% and 86%) and line metrics, so the
  swap does not re-wrap text and move the page. Re-measure them when a face or
  its weights change. Fonts are not preloaded: it did not reduce movement and
  held back the first paint by about 0.2 seconds on a slow phone link.
- Text keeps the sharp (ClearType) edges Windows gives it only on an opaque
  surface with nothing masking it. Do not put page text over a separately
  composited layer (`will-change`, a transform). A scrolling pane needs a
  solid background, and its dots scroll with it in Chromium (`local`), or its
  text goes grey from 150% display scale. The sidebar's "more below" cue is
  painted over the list, not masked out of it; a table that has columns
  further right still uses a mask and is grey until scrolled to the end.
  `fonts.spec.ts` checks the main surfaces at 100% and 150%.
- Use relative text sizes and readable line heights. Never shrink text as a
  responsive escape hatch. `--text-caption` is the floor for anything read,
  units after a number included. Plex Mono is cut to 400–600 and synthetic
  bold is off, so request 600 rather than 700; code, kbd and samp use the mono
  face at the size of the surrounding words. Exact semantic type-size consolidation belongs in
  the shared stylesheet, not a new per-panel scale.
- The type roles are 0.8125rem for supporting text, 0.875rem for controls,
  and 0.9375rem for body and analytical table data. The root remains 16px,
  grows to 17px at 1900 CSS pixels and 18px at 2500, giving a 2560px-wide
  workspace approximately 15px supporting text and 17px data text. Keep close
  grouping through spacing and alignment rather than reducing these sizes.
- Related controls share a compact group. Setup fields stay together, keep-rule
  actions follow their summary, and batch actions follow the totals. Settings
  uses a bounded description column so the control does not drift away from its
  label on a wide window. Narrow layouts wrap without remounting fields.
- Controls inherit the intended typography. Reserve sufficient height and
  padding for their labels; content may grow beyond the baseline density.
- The light-mode supporting-text token is dark enough for all three standard
  surfaces. Keep that coverage when adjusting its value, not just contrast on
  the lightest panel. The same applies to the status hues: tags and chips sit
  on `--panel-2` header, hover, and filter rows, so they must clear 4.5:1
  there too. Record measured ratios beside the token values in `app.css`.
- `--vault` is a cool slate, deliberately outside the warm status hues:
  vaulted is market fact, not success, caution, or error.
- Reuse spacing roles rather than selecting arbitrary gaps. Data cells may be
  denser than panel content, but dense rows must still accommodate wrapped names.
  Padding, margins and gaps over 2px, in px, rem or em, come from
  `--s1`-`--s6`, `--inset`, `--stack` or `--cell`; 1-2px nudges beside a
  border stay literal. A value takes the nearest step, and a midpoint takes
  the lower one, except a panel body, which takes `.ui-panel`'s
  `--s3 --inset`, and a gap of 6-10px between controls, which takes
  `.ui-toolbar`'s `--s2`. A negative margin that bleeds a title rail to its
  panel's edges is the panel's padding negated (`calc(-1 * var(--inset))`),
  so the two cannot drift apart.
- Component styles must not introduce independent colors, fonts, or radii.
  Add a semantic token centrally when an existing one cannot express the role.
  Layout-specific dimensions are allowed when justified by the content; they
  must not become a second spacing or typography system.
- Translated text keeps these roles. Japanese, Korean, Chinese and Thai drop
  letter-spacing and show `<em>` as weight rather than slant (app.css, keyed on
  `:lang`), because tracking breaks those scripts and their italics are
  synthetic. The document's `lang` is the chosen language, so English left on a
  translated page takes that language's casing (Turkish turns "FALLING" into
  "FALLİNG"): a language ships only once the text it shows is in the catalog,
  and English data inside an uppercase label carries `lang="en"`. Check a
  layout change with the
  desktop preview's `&lang=pseudo` (about 40% longer, accented) and in German,
  Japanese and Thai.

## Shared patterns

Prefer shared CSS for repeated appearance and Svelte components for repeated
behavior. Do not create wrappers for every styled element or introduce a new
component library just to consolidate the existing UI. Account for Svelte style
scoping: a class defined inside one component is not a shared primitive.

Current shared selectors in `app.css`: `.btn` with `primary`, `ghost`, `bad`,
`xs`, and `lg` variants; `.wrap.tw` and `table.tw`; `dialog.cryptobox`;
`.ui-panel`, `.view-header` with `.vh-end`, `.ui-totals`, `.general-banner`, `.ui-stack`, `.ui-toolbar`,
`.ui-field`, `.ui-input`, `.ui-notice`, `.ui-segmented`, `.shimmer-field`, `.action-banner`,
`.caution-edge`, `.action-edge`, `.table-note`, and `.tag`. Notices use
`data-tone="good|warn|bad"` for their semantic edge (the warn edge dashed), with
explicit readable text for meaning; a plain informational notice takes no tone. Keep feature-specific sizing local. These selectors are opt-in;
do not globally restyle similarly named legacy component classes by accident.
Inline status tags use the one `.tag` primitive in `app.css`; components may
position a tag but never recolour it. The border style carries the kind as well
as the hue: solid for advice (`peak`, `flip`, `hold`, `deal`, the Sell verdicts
`advice-sell_now` and `wait` and the verdictless notes `falling` and `reprint`,
advisor verdicts, the Rivens roll verdicts `roll-sellable`, `roll-almost` and
`roll-weak`, the set-or-parts verdict `set-wins`, and neutral `cheap`/`skip`),
dotted for facts (`vaulted`, `soon`, `auto`, `aug`, `unpriced`, `relic-tag`,
`set`, `slow`), dashed for cautions (`stale`).
Only advice that says act now is green; waiting verdicts (`hold`, `wait`,
`roll-almost`) are ink. Vaulted uses `--vault`; cautions use `--warn`; no tag
uses `--bad`. Filter chips that select by a tag reuse its class.
Use `table.tw.fixed` when declaring fixed column proportions; setting only
`table-layout: fixed` leaves the automatic item-column sizing rule active and
can collapse numeric columns. Verify every column, not just document overflow.

The hosted and desktop shells share `src/shell.css`. Its `data-shell`
attribute limits those rules to shell-owned markup, preserving component style
isolation after extracting the shells and shared FAQ. Feature components do not
add this attribute. The reward surface does not consume those selectors.

Shared panel and banner rules replace formerly component-scoped copies in the
shell, Watches, Ledger, and update notices. Every task view shares one header
grammar: the title, a one-line lede beside it, and in the adjacent end slot (`.vh-end`)
either its comparable totals in a `.ui-totals` strip or its primary action
(Check live on My orders). Related context and actions sit beside each other
rather than stretching to opposite window edges. The lede wraps before the end slot does. A view
does not hide its description in a hover-only info mark.

In the workspace the status strip is one line at every sidebar width (above
900px) and in every state; a strip that broke onto a second line looked like a
layout fault. The scan cell takes the slack, and a long scan name or status note
stops at two lines inside the strip's own height. When the cells still do not
fit, the strip sheds words in steps (`data-fit`, set by StatusStrip): first the
scan name and the market's freshness word, then the absolute scan time, the
source label and the live order count, then the Market and WFM labels. Each
stays in the accessibility tree, the status dots carry freshness, and the
Refresh menu repeats the scan name. The last step stops wrapping and lets the
status note and the activity message end in an ellipsis, with the full text in
the tree; when even that would clip (enlarged text), the strip wraps instead.
This is the one intentional exception to strips growing vertically.
The desktop window has no system title bar, so it looks the same on Windows
and every Linux desktop: the strip is the title bar. It ends in the window's
own Minimize, Maximize (Restore while maximized) and Close: small outlined
squares (26px, the control radius) grouped in the top-right corner behind an
outline rule, whose width the strip reserves so nothing runs under them, even
when it wraps. Hover is the quiet `--panel-2` step, and Close inverts to the
ink pair; Close still hides to the
tray. Anything in the strip that is not a control drags the window, and a
double-click maximizes; its menus do not. On the first-run page the strip is
the window's top edge too, full width and unframed, with the reading column
below it. That page scrolls as a whole, and the strip stays in place above it,
so the window can always be moved and closed. On Windows the platform resizes from outside the window, draws the
outline and (Windows 11) rounds the corners. Linux draws none of that for a
frameless window, so there the window is transparent and, unless maximized,
the page sits inset in it: a drop shadow (`--shadow-window`) in the margin
shows where the window ends against other windows, a 1px `--accent` outline
draws its edge, and the margin (`--window-inset-*`) is the resize border,
with the resize cursors. The window is larger by the margin, so the page keeps
its 1200×480 minimum; the numbers live in `tests/fixtures/main-window.json`.
Maximized, the page is flush, with no shadow or outline. The shell has no
width cap: maximized on any screen, the sidebar, workspace and strip fill the
window edge to edge, and the workspace scrollbar sits at the window's edge.
Reading width is each view's own (a settings panel, a table), never the
shell's. Windows 11's snap layouts flyout on Maximize
and the Alt+Space system menu are not offered. Below 900px (the browser
preview only) the buttons take a row of their own above the stacked strip.
The desktop window opens 880px tall, so every view in the sidebar and its foot
show without scrolling, and shrinks to the screen's usable height on a shorter
screen. There the view list scrolls and keeps the current view in sight, clear
of its fade, however the view was opened and when the window gets shorter; otherwise it stays
where the player scrolled it, and the page never moves with it. The focus ring on the current view is
drawn inside its ink fill. At 600px tall or less the workspace draws its gaps and
notices closer, and Sell drops its subtitle, the ranking line and the weekend
line, so the first pick is on screen at 1200×480 with two notices above it, and
still with the "Nothing is being kept" card or the skipped-page notice among
them, in English and German. The card puts its button beside its words, and the
keep strip under it leaves out what the card says: its summary and its own Change
what I keep. The card, that notice and the strip stay this compact up to 720px
tall, where the lines Sell drops are back. In the shell only the workspace scrolls: the page itself never does, so content
inside the workspace is positioned against it, never against the page.
The desktop window's minimum width is 1200px: the widest view, Sell, fits
beside the full sidebar from 1360px and beside the icon rail from 1200px,
and every other view fits beside the full sidebar at 1200px. The workspace
never scrolls sideways; a table that still cannot fit scrolls inside its own
box. The strip's fullest state fits from 960px plus the 120px of the window's
own buttons, inside the 1200px minimum, and the narrow stacked strip
remains for the hosted preview and small browser windows. A cell never shrinks below its content and paints over
its neighbour. Orders to
fix and Baro's countdown are sidebar badges beside the views they open; the
strip keeps them only on the first-run landing, which has no sidebar. Orders to
fix counts listings, once each whatever is wrong with them, and so do Sell's
Needs fixing, the Issues filter and Gaming Mode; an interrupted batch adds a
"!" of its own, never to that count. The
strip's activity cell is the one place scans, listing sends, visibility
changes and live checks report: an ink square while busy, then the result,
which stays until something replaces it. An older result never replaces work
still in progress.
Existing analytical table variants retain their feature-specific column layouts.
Listing review uses the shared button patterns, readable deselected rows, and
keyboard focus containment/restoration; native authentication dialogs retain
their own browser-provided modal behavior.

Trade Session groups the joined goal choices and trade budget in one setup
region. The active goal description stays visible; the optional platinum target
and complete-set choice live in an in-place disclosure. Allowance uncertainty,
scan/retry actions and failures remain visible outside that disclosure. A titled
batch panel groups totals with live-price and review actions, followed by the
fixed analytical table. All quantity, per-trade, price-source and buyer-comparison
details stay available; Compare buyers opens its comparison in a row under
the item it is about. A row plans its whole listing: it starts from the copies
the item's live order holds, says so under the name, and its lot covers them.
The batch and its review word trades in one line, "N new trades · M for copies
already listed · K left today", and the batch adds a muted count of live
listings outside it. With the orders unread, or whenever listing is blocked (signed
out, locked, a scan running, an unresolved goal), the batch goes on the estimates under a warn
notice: the total says "estimated potential", each row "estimated sellable", and
the trades are "about", without a count of copies already listed. An estimated
batch kept on screen after the last trade stays labelled as estimated. Review batch
stays off while listing is blocked, and once it opens until the batch is counted
again. If the orders still cannot be read, the batch stays labelled as estimates
and the review reads them before Send. When a listing changes under an open review, the review
plans the batch again, says so in one status line, keeps what was typed on
unchanged rows, and sends nothing in that click. A set is offered only when it
sells better than its parts, the answer Sell and Set picks give
(`planners::sells_as_set`), and it is held on the Wait its Sell row gives
(`sell_filter::set_advice`); its
parts' copies go to the set first, and its row names the parts by their short
names and what they ask together; a set left out names the parts that wait
with it. A batch row lists at the market's clearing price, the price Sell and
My orders show. One more than 30% under or over the 48h average carries a
one-line marker under the ask on the dashed `--warn` edge ("▼ 33%" or
"▲ 41%", the native signed percent rounded away from the band so it never
reads 30%), and the full caution as visible text in the Why column ("33%
under the 48h average (29.5p): check before sending."); the player decides.
An item with no trade in 48 hours has no 48h average: the snapshot gives its
90-day median instead, and the caution names that ("33% under the 90-day
median (12p): check before sending.", no longer than the 48h wording, so the
row height holds); the listing review's tooltip and the Avg column guide say
why.
At the first fitting step the Why column keeps 14rem, so in English and
German at 1200x480 and 1360x880 a cautioned row is no taller than the same
row without the caution; at the narrower steps it gives way like the other
columns. A row that relists a live
order shows the price change per copy ("Relists 5 · 26p → 20p"), whatever lot
the order is listed in. Review batch says beside itself why it is off (a saved
batch, an unknown allowance, a budget out of range); an empty batch leads with
the reason when every item shares it (in English only, since the planner
words its reasons in English), and the excluded list opens when it is
short. With an interrupted batch saved, its banner shows here as on Sell, its
items are left out of the plan, and Review batch stays off until it is resumed
or discarded. The banner names the items it still holds ("Waiting: Primed
Flow ×2, …") and asks before Discard in a plain inline question row, with no
tone edge of its own and the destructive button red; Keep it takes focus,
Escape backs out to Discard, and after a discard focus returns to the view. Its expanded listing review scrolls as a whole in short windows
while keeping a usable table region; before/after order details must not collapse
the editable rows. The keyboard boundary also handles focus moving to the document
when a focused refresh button temporarily disables itself.
Above 900px the sidebar's right edge is a separator: drag it to set the width
(176-320px), or drag it under 128px to collapse it to the icon rail
(`--sidebar-rail`). With the keyboard, ← and → resize it, Home and End jump
to the narrowest and widest, and Enter collapses or expands; Space does not,
so tabbing past never collapses it. A double-click or the foot's rail button
toggles it too. The width and the collapsed state persist (`sidebar` setting).
On the rail each view keeps its icon (`NavIcon`) and its badge, a count
under the icon so a long one never covers it; its name is
the button's accessible name and shows in a tooltip on hover or focus. The
handle follows the view list in Tab order. The views come in three groups: Trade
holds what leads to a sale or a date, Manage the player's own listings and
records, and Library what is read now and then, Meta Drift (yearly figures with
no action) before FAQ and Settings.
Below 900px the sidebar foot (project links, feedback and the build label)
follows the workspace instead of preceding it, and at phone width the brand
heading is visually hidden, so a short window reaches its first decision.
The shell measures its wrapped status header into `--sticky-header-clearance`;
document scroll padding keeps focused/scrolled content below that header, including
narrow and enlarged layouts. This is a measured layout value, not a fixed spacer.

| Pattern | Contract |
|---|---|
| Panels and title rails | Clear heading, restrained inversion, faded internal separation. Panel and dialog titles are always rails; controls may sit in a rail, status chips may not; titles and adjacent status copy may wrap. Anything placed on a rail uses the `--rail-*` pair, whatever its heading level; rail buttons are outlined in that pair rather than filled. A hovered rail control takes `--rail-hover` (`--rail-fg` 14% into `--rail-bg`) with `--rail-fg` text, never the paper `--hover` or the ink inversion, which on the light bar is the bar itself; its focus ring is `--rail-fg`. The rail surfaces are one list in `app.css`, repeated in the focus-ring rule and the two hover rules; `design-system.test.ts` keeps the three copies identical, fails when a rule paints `--rail-bg` on a surface missing from the list, and fails when a shared hover that fills a button with paper or ink would outrank the rail hover. A tab group on a rail marks its selected tab as the inversion (`--rail-fg` fill, `--rail-bg` text), as `.ui-segmented` does. Select Controls on rails in the living styleguide's Data state control |
| Toolbars | Group related controls; allow wrapping without changing the logical or keyboard order. A control row that mixes labelled fields with a button aligns their control edges (bottom-aligned) and gives the button the field height (`btn lg` for 32px inputs) |
| Tag filters | The Sell view's market tags keep one line: the broadest item types and slots (never rarity, the catch-all weapon, or names), then any selected tag, then a dashed `+ N more` button. It opens a list under the line, closed by Escape, with a box that narrows it as you type (letters running on inside a name, or the start of each name word in any order: "kit jat" finds Jat Kittag) and the tags grouped as the game sorts items: type, slot and class, rarity, relic era, companions, then the mods that belong to one Warframe, weapon or companion. Each group is a bounded `--panel-2` box under its caption; the small groups share a row. Nothing moves under the pointer: a tag picked in the list stays there, pressed, and joins the line when the list closes; Clear and the OR note keep reserved space in the list's search row; a chip reserves its bold width. The filter bars hold their place while the Top picks above them change height (`ui/hold-place.ts`): growth is scrolled away, and a shrink the scroll cannot absorb is held as a gap that later growth fills. Breeds fold into their species (a Huras Kubrow's precepts are kubrow mods), category tags read as words, and names read as the game writes them. Check it in `?preview-desktop&sample=large` |
| Buttons and links | Clear action labels, consistent emphasis, visible focus; navigation uses links and actions use buttons. Links carry a solid `--faint` underline; inside table cells it shows only on row hover or focus |
| Fields | Persistent accessible labels, units and constraints nearby, actionable validation; placeholders are not labels. Checkboxes and radios use the shared square box in `app.css` (checked is the ink inversion); components may size it, not recolour it. Text-entry focus draws over the field's own border so it reads as one frame. Number fields hide spinner arrows; arrow keys still step. A wheel over a focused number must not change it unseen: `{@attach steadyNumber}` (`ui/steady-number.ts`) scrolls the surface instead, never the page behind a dialog, since Chromium steps the number. Every number field uses it, and `design-system.test.ts` finds one that does not. Dropdowns are `Select.svelte`, never a native `<select>`: the platform draws a native select's field and list (a white GTK box and menu on Linux) and neither takes the theme. Its field is the text input's box with a trailing ▾; its list is a menu (`--panel-2`, ink outline, offset shadow) in the top layer, opening below the field or above it when that has more room, and scrolling within the window. The chosen option is the ink inversion and the option under the keyboard or pointer carries the row cursor's square. An option whose word does not explain itself takes a `hint`, a caption line under it in the list only. It keeps a native select's keys (arrows, Home/End, Page Up/Down, typing to jump, Enter, Space, Tab and Escape) and its name and value for assistive technology. Name it with `labelledby` or `label`, not a wrapping `<label>`, which would read the chosen option into the name. Option labels do not repeat the field label |
| Mode selectors | Explicit selected state and accessible semantics; descriptions remain readable when the group wraps. Single-choice groups use `.ui-segmented` (joined, faded inner rules, wraps rather than scrolls); the selected option is always the ink inversion, whether it is marked with `aria-pressed`, `aria-checked` or `aria-selected`. Mode cards that carry descriptions keep the card shape but use the same selected fill, with a title that outranks the description |
| Prompt banners | `PromptBanner.svelte` offers something optional that is safe to ignore, such as an opt-in or a support link. It uses the neutral panel with no toned edge, because an invitation is not a warning, and says that ignoring it changes nothing. Its title names the benefit, the body states what happens, and the actions are the accept action, an optional link to the full control, and Not now. A launch shows at most one prompt, never while that launch's automatic “What’s new” is pending or open, and asks are at least a week apart across prompts. Each prompt sets its own delay, launch minimum, gap and ask limit (`frontend/src/desktop/prompts/policies.ts`, highest priority first); showing it counts as an ask, so ignoring it equals Not now, and accepting retires it. The support note is yearly instead: it is due once every calendar year whatever the last answer was, never in November or December, so its dismissal reads Not this year and no control may promise it will not return. Its actions sit under the text (`stacked`), not at the far end of the row. The New Year card takes that year's ask in its place, even within a week of another question, beside an open one or before “What's new” is read, because the player sees the card anyway. A question whose answers include “nothing” passes `dismissible={false}` and has no Not now: it is answered in its body, then confirms with a link to Settings and Close. If saving the answer fails, it offers those two as well, because no answer could put it away. Prompts stay out of first run and active trading, and step aside on the view that already holds the full control. Select Prompt banner in the living styleguide's Data state control |
| Seasonal look | From 20 December to 6 January, by the player's calendar, `desktop/seasonal/` hangs ink lights from the top of the page, which scroll away with it, settles snow on the top edge of each outer panel, and lets small square flakes fall over the open ground (drawn above the page and left out wherever a panel, control or word is, because a layer under text costs it its sharp edges; about one per 9,600 px², 20 steps a second, only while the window has focus). Decoration only: ink, `--border`, `--panel` and the snow's own white, no status colour, no layout change, no pointer target, and it is painted behind the panels. The strip of lights is dropped where the shell stacks. At midnight on New Year's Eve an open app counts down ten seconds in a corner card, then greets the player with that year's support note when it is due. The card never moves the page or takes focus, waits up to an hour for a trade or listing review to finish, and is skipped by an app opened after midnight. Settings, Appearance turns all of it off; Gaming Mode, the reward overlay and the hosted site have none of it. See it with `?preview-desktop&sample&season` |
| Status and notices | Explain what happened, its consequence, and any next action; never rely on color or a transient toast alone for critical information. A live region is in the page before its first message, so that message is read out; a confirmation toast is polite and fades, an error toast is an alert and stays until dismissed or until the same action succeeds, one at a time (a new error replaces it; a batch such as Fix all reports its failures in one). A price check on an edit fades like a confirmation and brings back the error it covered. When a focused error goes, focus returns to the control it was about (the row's Fix, ✎ or Remove), or to the view if that is gone; it never moves to a toast that fades. A 3px left edge is reserved for meaning (toned notices, toned toasts, action-needed notes, Baro's visit window): dashed `--warn` for a caution, solid `--good` or `--bad` for a gain or a failure, solid ink for an action or the visit window. A toast with nothing gained or broken (no watch hit) is info and has no edge; never nest one edged surface in another. Stale market data is a caution: a dashed `--warn` chip in the header and a warn-toned notice, not a red dot; a stale inventory dot is a hollow dashed amber square, and a refresh that failed takes the filled red dot. The pending-batch banner's edge follows its phase: ink while a batch waits to resume, dashed amber only while some listings' outcome is unknown, red when resuming or saving failed |
| Tables | Preserve meaningful columns and item identity; align comparable numbers. Every table fits its pane through the shared fit steps (see Fitting tables), so the page and the table do not scroll sideways at any supported width. Overlay scrollbars hide that a table scrolls, so a scroll box holding a table that still overflows (enlarged text) fades its right edge while more columns sit beyond it, and drops the fade at the end or when the table fits; the sidebar's view list fades its bottom edge the same way on a short window. Prefer content-sized columns (no `fixed` layout) where numbers and buttons have a natural width, so the item and prose columns take the rest. An item picture and its name sit together in `.item-id`, so a long name wraps beside the picture, not under it. Pictures carry no per-image credit; their source is credited in the Item lists setting, where pictures are turned on, and in the site footer. The price a row is about (`td.price`) is ink at 600 with a quiet unit; volume and other context stay muted. A sortable header is a button inside its `th`, which carries `aria-sort`, and its column is wide enough for the label plus the sort arrow. Column explanations live in one Column guide dialog beside the Columns menu, not in per-header popovers; Baro's board has one beside its count for Now and p/100d, whose headers carry the same text as tooltips. A menu that opens past the window's foot, as the Columns menu can, scrolls itself into view. The gap between a name and its tag belongs to the name, so a tag that wraps lines up under it; a tag or label is always one box, never split in two. A table's action column sits beside the item, so Top Picks keeps List and hide in view while price and reason scroll. Select Sell table in the living styleguide's Data state control for the production pattern |
| Sparklines | `Sparkline.svelte` draws recent medians in ink, a dotted `--faint` rule at the 90-day median, and an ink endpoint dot whose height against that rule shows the move; direction is never coloured. The baseline shares the line's scale, so its distance from the line is honest. Sell's Top picks always show a Trend column beside Low ask, whatever the table's Columns choice, because the 7-day shape helps decide between selling now and waiting. To fit, it hides first (rank 1), before Vol 48h (rank 2) |
| Meters | `Meter.svelte` shows a share of a whole: a short label, the value in words ("9 of 14"), and an `--ink-bar` fill on one square `--panel-2` track. The words carry the value; a share with nothing to judge yet keeps an empty track and says why ("too recent"). Used for Ledger listing outcomes, Baro's ducats from spares, and the update download (bytes of the size and the current speed, then "Installing" on a full track once the installer runs). Select Meters in the living styleguide's Data state control |
| Range bars | A spread drawn on a shared scale: a `--muted` hairline from minimum to maximum over a dotted `--faint` track, and a 2px ink tick at the median. Every row in the column uses the same scale (Rivens' DE range column: 1p to 10,000p, logarithmic), so rows compare down the column. The values stay as text beside the bar, which is decorative to assistive technology. Rivens' Check offer draws DE's range, players' prices (the middle half, with a tick at their median) and the offer as one row each on that same scale, name and values beside each bar and a dotted guide at the offer; below 44rem of table width the text sits above its bar. Labels are never placed along the axis, where they collide or part from their marks |
| Disclosures | `<details>` summaries share one glyph from `app.css`: ▸ closed, ▾ open, in the label face. Menus keep a trailing ▾; `+` marks add actions only. Rail section toggles pair the glyph with Show or Hide. Every caret and marker drawn as text (▸ ▾ ▲ ▼ △ ◂ ◈) comes from TennoWorth Math at the front of each stack, since the Sans and Mono have none; add a new shape to `SHAPES` in `scripts/build-fonts.py` and to its `unicode-range` in `app.css` before using it |
| Dialogs and popovers | Stay within the viewport; provide reachable dismissal and actions, visible focus, and appropriate keyboard behavior. Footer actions sit at the bottom-right, secondary before primary. Popovers holding controls close on Escape and restore focus to their trigger; the Sell filters popover leads with a caption row and an outlined Close filters button over a hairline |
| Review surfaces | Make consequential changes explicit, preserve edits, and distinguish existing state from proposed state |

Loading, empty, error, disabled, selected, hover, and keyboard-focus states are
part of each applicable pattern, not finishing touches.

## Keyboard navigation

The hosted page starts its tab order with Skip to item search; the desktop
starts with Skip to current view. Long market tables offer a focus-only Skip
link and a named, keyboard-scrollable region. These links appear above chrome
only while focused, using the standard panel, border and focus tokens.

Keyboard shortcuts opens a native dialog from the hosted footer. On the
desktop the key legend under the view (Key legend) carries Search, Go to and
Shortcuts as buttons, so the sidebar foot shows the Keyboard shortcuts row
only below 900px, where the legend is hidden, and on the first-run screen
in the header. Shortcut utilities never precede or push down the view
navigation. Select
Keyboard navigation in the living reference’s Data state control. Search defaults to `/`, help to
`?`: these match the typed character on the active layout, including Shift and
AltGr, rather than assuming US punctuation positions. Each can be recorded
again or disabled; only these deliberate preferences persist through the
settings store. Layout information stays in memory and is never transmitted.
Optional browser keyboard-map access adapts the desktop destination shortcut's
key label, refreshes on layout changes/window focus, and falls back gracefully
when unavailable or denied. It does not guess shifted punctuation combinations.

Desktop help includes Go to a view; Ctrl+K opens the same picker directly.
The shortcut uses Ctrl (Command on Apple browsers) and the locally labelled
KeyK position when a layout map is available, or the letter K otherwise. Its character can also be recorded in help when automatic
labels are unavailable or a different binding is preferred. The picker lists the currently available sidebar views;
arrow keys choose, Enter opens and Escape restores focus. It opens on the
current view and also lists the Settings sections by name and by what they
hold (theme, popups, overlay), so a setting is two keys away. F6 / Shift+F6
cycle between the status strip, the sidebar's views (landing on the current
one), the sidebar foot, a price-watch hit while one shows, and the workspace.
Keyboard activation of a view, or of any button that switches views (My
orders →, a banner's link), focuses the new view's heading without resetting
retained search, drafts or scroll; when the view kept its scroll and the
heading is out of sight, the first control in sight takes focus instead.
Keyboard-opened disclosure menus focus their first usable choice; Escape keeps
the owning menu's existing close-and-return behavior.

Shortcuts leave text fields, selects, editable content, composition and modal
dialogs alone; checkboxes, radios and drawn selects do not block them. A
popover or non-modal dialog blocks them only while it holds focus, and closes
when focus leaves it and its trigger (`closeOnFocusOut`). Escape in a search
field empties it first; a second Escape belongs to whatever owns the field. They are confined to the focused main window;
they never register game-global keys or bypass listing review. Help and the
picker scroll as whole dialogs in short windows, contain focus and restore it
when dismissed. Character choices remain reachable by visible controls even
when single-character shortcuts are disabled.

Focus is never dropped to the page. Shared behaviours in
[keyboard-actions.ts](../frontend/src/ui/keyboard-actions.ts) keep it in place:

- A control whose own action is running uses `{@attach busy(…)}` (aria-disabled,
  activation swallowed, text fields read-only) instead of `disabled`, which
  moves focus to the document in WebView2. `disabled` stays for states that
  last, such as a paused list after a failed refresh.
- An action that removes the control it was pressed on moves focus to its
  replacement (Hide → Undo, Edit → the price field, Remove → the next row's
  Remove) or to the view, never nowhere (`focusLater`, `focusView`). Dismissing
  a banner, prompt or notice is the same: `focusLater()` with no target sends
  focus that fell to the page to the view, and `ifDropped` lets work that
  finishes later move focus only if the player has not moved it.
- A row of choice buttons is one Tab stop (`{@attach roving()}`): arrows and
  Home/End move focus without pressing, Enter or Space chooses. Radios that
  change something outside the app, such as the warframe.market status, move
  the same way and send only on Enter, Space or a click.
- A destructive one-key action asks inline first, with focus on the safe
  choice and Escape backing out: Clear saved scan, Clear history, Remove a
  watch, Delete an order, Sign out, Delete recent reports. The question is an
  untoned `.ui-notice` (an ink edge); only its destructive button is `bad`.
  Escape in an edited listing review asks before discarding the edits.
- A text field that edits in place saves on Enter and cancels on Escape, and
  an add field adds on Enter and keeps focus for the next entry.
- A text suggestion list is a combobox: the field keeps focus, arrows move
  `aria-activedescendant`, Enter picks, Escape closes the list.
- A date grid is one Tab stop moved with the arrows (Calendar).

## Continuity and waiting

The app never shows the wrong screen while it waits. Until startup has looked
for the saved scan, "no inventory" is unknown, not empty: the workspace shows
the Sell layout with placeholder rows and the strip says the scan is loading;
the first-run page appears only once the saved scan is known to be absent.
Placeholders are static hairline bars at the final row height (no shimmer),
and Top Picks holds its place while sale values calculate, so the table below
does not drop when they arrive. It also waits for the first prime calendar
advice, so the picks do not reorder once read, and that advice waits up to two
seconds for the year of price history. Past that, or when there is
none that ends within the last five days, the picks show on the calendar and
90-day prices alone, a plain notice above the view (in Gaming Mode, above the
picks) says so, and they rank once more when the history lands. Check it in
`?preview-desktop&sample=no-history`. Nav entries that depend on prices stay in
place while the market snapshot loads. At startup Sell holds its own shape: the
heading and lede, the Top picks panel with the named wait, and a second panel
of rows. The hosted landing holds a screen of
placeholder rows under its loading notice, and the sections that follow the
market (Community usage, Questions) wait for it, so a refresh never shows them
at the top and then drops them below the market panels. A deep link into
those sections lands once they render.

Loading is not empty. A list or view that is still fetching (Watches, Ledger,
My orders, notification history, the Sell layout at startup, the hosted landing) shows
`ui/LoadingRows.svelte`: a `role="status"` line naming what loads ("Loading
your trades…") over static hairline rows, and no count, total or "No … yet"
line until the answer is in; the My orders filters read `-` until then, and
after a first load that failed. The views built on prices (Relics, Rivens,
Calendar, Meta Drift) sit behind one market gate in the desktop shell. While
a scan is loaded or loading and the market is on its way, the gate shows the
view's title over loading rows; with no scan there is nothing of the
player's to price, so the views do not wait. A failed load with a scan shows
the bad-toned notice with Reload market in Relics and Rivens; Meta Drift is
offered only while the market loads and drops out of the sidebar when it
fails. Calendar shows that notice whenever the market failed, scan or not,
draws the dates that need no market under it, and waits only for the
notices; its empty Next up says the market dates wait for the snapshot
rather than that nothing is coming. Past the gate each view shows only its
own empty state, from its own data.

Missing is not zero. A value the app does not know is `ui/Missing.svelte`: a
muted `-` whose tooltip and screen reader text give the reason ("No sell
orders in this snapshot", "Unknown until the copies you can sell are known"),
and `…` while it calculates; the sidebar's not-yet-known counts use the same
`-`. In the Sell table a missing Low ask or Top buy, a Stack value or Raw
value with no price at all (nothing sellable at a known price is a real 0), and a
Priority, Stack value or Raw value whose copies no allocation places, sort
last in either direction (`market_domain::sell_filter`), so a sorted
column never leads with dashes. Totals built from unknown parts are unknown,
never a sum that treats them as 0; a check that found nothing says so in
words ("No visible buy order takes your …") instead of printing sums of zero.

An item is worth one thing on every page: its clearing price, what a copy
would likely sell for (`market_domain::math::sell_priority::sale_value`). Stack
value and its total, the change since the last scan, Set picks, Trade Session,
relic values, the relic overlay, Gaming Mode's picks, Baro's board and notice, the
site's list of his stock, the tray and the digest all state that value. The
overlay's live refresh replaces the snapshot's lowest ask with the cheapest live
one within reason and runs the same rule again, so a 1p listing neither prices a
38p part nor takes its BEST. Five asks from three sellers or more, all far under
past sales, are a fall, read by the middle seller; fewer leave the saved price,
no higher than the usual sale price. The overlay and Gaming Mode's Last reward
both mark a price "live" or "cached". Set or parts is decided on it too: the
muted figure under a set row's Low ask is what its parts would sell for, not
what they ask.
A different figure says what it is: a listing review totals "at these prices", a
Gaming Mode pick "lists at" the player's price rule beside its value, and the
Watches search says "Avg". Trade Session plans listings, which are whole
platinum, so it rounds each copy's value up: two copies at 22.5p are 45p in Sell
and 46p in a session. Stack value shows the
price it used as `@38` when that is not the Low ask in the row. Avg and Raw value
are optional columns that no preset turns on, and the Min price filter reads the
clearing price, not the average.

A stand-in is not the figure it stands in for. An item with no trade in the
last 48 hours has no 48-hour average, so its Avg is the 90-day median
(`market_domain::math::avg_is_90d_median`, read against the 48h volume of
the same rank or variant as the price). `ui/AvgPrice.svelte` draws it like
any other price, not muted: grey reads as unavailable, and the price is real.
An asterisk hangs in the cell's right gutter, so the digits stay aligned and
the row neither widens nor grows; its tooltip and screen reader text say
"90-day median: no trade in the last 48 hours". A table showing one ends in a
footnote that repeats the words after an asterisk, on the fit note's faded
line (`.table-note` on the desktop, `.line` on the site), so a phone that has
hidden Vol 48h and has no hover still explains it. The mark is ink, not amber:
it names a different basis, not a doubt, and the few sales behind it are
already the "slow to sell" line in the Vol 48h column. Select Sell table in the
living styleguide's Data state control to see one.

A load or save error offers a way forward. `ui/RetryNotice.svelte` is the
bad-toned `role="alert"` notice with the action that repeats the failed request
beside it (Try again, or the specific action: Reload market, Retry loading
preferences); the button is `{@attach busy(…)}` while the retry runs and the message
stays until it succeeds. A failed save names what it tried to change and sits
under that setting. Gaming Mode uses its own `.gm-notice` with a Retry button
of the same behaviour.

A visited view stays mounted while another is on screen, so its search, page,
scroll and drafts survive the trip; global shortcuts act only on the view on
screen. A view that fetches on arrival (My orders) refreshes when it returns
with the last rows in view, and a failed refresh keeps them readable with
changes paused until a refresh succeeds.

What a click did shows where it was made. While copies of it are left to sell, a
listed pick becomes a receipt in its own row: Make visible takes List's place
beside the item, and the reason cell leads with the state tag (listed, hidden
or visible) and ends in My orders. Both wrap rather than clip. A send that
lists every free copy leaves no pick and so no receipt; the hidden listings
line (below) then carries the next step. Own
shows the copies listed at that rank and variant. Both say what the account's
orders say, from the read the free copies come from: the send vouches for a
receipt only until the next read of the orders, and a listing that is sold,
edited or deleted anywhere changes or drops its receipt at the next read,
whichever view is open. A created listing no read has shown yet stays listed
for a minute, and one the app cannot read stays listed; My orders and Gaming
Mode's Orders say how many it cannot read, never "No active listings". Hiding a pick leaves an Undo receipt in its
slot until the pick set changes. A scan that lands while the table is on
screen updates values in place and keeps the row order; the count bar offers
Re-sort, and sorting or filtering applies the new order. Empty inventory is not
a failed request. Missing data is not zero. Estimates must be labeled as such,
and background refresh must not silently replace user edits.

A hidden listing cannot sell, so Sell says so in one line above the keep strip:
"3 listings are hidden from buyers · Primed Flow, …", Make visible and Keep
hidden. It is a `.ui-notice.action-banner` at control size with plain buttons,
so Top picks stays the loudest thing on the page, and Gaming Mode's Sell now
shows it as a `.gm-notice` above the picks without moving the cursor; when the
line goes with the cursor on it, the cursor goes to the first pick, or with no
picks to the section's next step (Back to Default). While Make visible works,
the line stays and names what it named at the press, although a changed listing
is being checked again. Make
visible is offered only when the line names every listing with its copies and
price, up to three ("Primed Flow ×6 at 30p"), and the scan has nothing against
any of them. Past three it names two, counts the rest, and in place of Make
visible has a My orders button, which opens its Hidden filter; in Gaming Mode
the button opens Orders on those listings alone. It does the same when the
scan vouches for nothing (none yet, the inventory changed since) or only
suspects a problem. A saved scan is enough: the app does not remember across a
restart that the inventory changed, so after one the button rests on the saved
scan until the game reports a change or a new scan lands. The press reads the
orders and their verdicts again first and shows those that read still finds as
named; a change on the website after that read is not seen. It leaves out
listings hidden on purpose: Keep hidden, or asking to hide one in My orders or
Gaming Mode's Orders, whatever the market answers, is remembered
(`kept-hidden-listings`) until more copies of that listing are sent or a
resumed batch adds them; a new price alone does not bring it back. It also
leaves out listings the scan is certain are not owned, over what is owned or
kept, which My orders fixes, and any whose check has not answered yet. It says
nothing while the orders are unknown (locked, signed out, unread), nor while
receipts on screen in Top picks already say it for every listing. When some
could not be shown it keeps those, turns bad-toned and gives the reason.
`hidden-listings.spec.ts` covers it.

Gaming Mode's Orders opened from that line lists exactly the listings the line
counted, each with Show as its one action and what may be wrong with it, if
anything, on its row. Those kept hidden, or that the scan proves wrong, stay
under Show all with their own actions. A row being checked again stays; one a
read removes from under the cursor sends the cursor to Show all. The heading
still counts every listing that needs a fix and says Show all brings Fix all
prices back. The view lasts until the player leaves the section or picks Show
all: after the last listing is shown it stays, empty, with the cursor on Show
all, so one press too many does not land on another listing's Hide or price
fix. It is not My orders' Hidden filter, which Gaming Mode ignores.

Retained inventory displays its original absolute timestamp alongside a live
relative age. Identify saved and imported snapshots explicitly. A failed refresh
keeps a textual status beside that timestamp even after error details are
dismissed; only a successful replacement or clearing inventory resets it.
A market snapshot that fails to load is a bad-toned notice on Sell, in both
layouts, with Reload market. Reload runs the snapshot load startup uses, the
button is `{@attach busy(…)}` while it runs, and the notice stays until a snapshot
lands. The prime calendar advice warning's Retry, and Gaming Mode's Retry on a
failed calculation, are busy the same way while the retry runs, with the error
kept in place, so a second press cannot restart the run and focus stays on the
button.
A scan with no tradeable items explains that saved inventory remains visible,
in an informational notice, separately from an acquisition or processing
failure. Its heading must not claim that the refresh failed. The living styleguide’s
Error state demonstrates these retained-data notices.

For listing review, keep before/after price and quantity changes, visibility,
and relevant uncertainty readable. A design migration must not change trading
calculations or create a second execution flow. New planning surfaces use the
same patterns without treating illustrative mock data as production behavior.

The listing review tells a caution from a refusal. A price more than 30% from
the one the review suggested (and, on a row with no price rule of its own,
from the 48-hour average, or the 90-day median it names for an item with no
trade in 48 hours) is a caution: a dashed amber `--warn` border and a
tooltip, described to assistive technology but not marked invalid, and Send
stays on. So is a price well under the cheapest seller, by the gates that mark a
listing underpriced in My orders: the suggestion follows what an item has sold
for, so the tooltip names the ask beside what the item has sold for and says the
player may ask for more. That choice is not left to a hover: a muted line under
the item name, where the wait advice sits, reads "Lowest ask 50p, sold for about
20p: you may be able to ask more" for as long as it applies. The same line says
the opposite of a price above the lowest ask of a crowded book (20 or more
sellers, the 20 cheapest within 10% of the 5 cheapest): "20 or more sellers
within 10%: match the lowest ask, 59p, to sell first". It is muted text, not a
caution, and only one of the two ever shows; the first wins, which matters only
to a price rule that asks for more than the lowest ask. It goes once the price
matches or undercuts, and is never said when the lowest ask sits apart from the
crowd (more than 10% under the five cheapest), is under 5p or is not whole
platinum, since matching it is then poor advice or impossible. My orders says it
in the Health cell of the row whose price is being edited, from the live ask
once checked, and not where that cell already names a price to move to. Two
cautions on one price read as two sentences.
The focus ring sits outside a marked field's border here, not over it, so the
dashed or red mark stays in sight while the price is edited. A price already under the asks is never called too high
for its average or its suggestion, which would argue it further down; Trade
Session's mark follows the same rule. Nor is a price at the 5p minimum, which has
nowhere lower to go. An ask past three times the suggestion, as it stood before
the 5p minimum raised it, is a wish and counts for neither. A value the send would refuse (a
price outside the listing caps or under a third of what the item goes for, the
lower of its clearing price and, in a book of five asks or more, the average of
its five cheapest, a
quantity past what the row may list, or units per trade) is marked `aria-invalid="true"`, which draws the `--bad`
border as `.ui-field` does. Its reason, with what would pass ("10p or more
passes"), is the field's tooltip and its `aria-describedby`; a scan rank past
the item's top rank, which has no field, turns the rank text `--bad` with its
reason as the tooltip. The footer repeats the first one with the item
name in `--bad` beside the disabled Send. The review opens with focus on its
title, where no single key changes the batch; Tab moves into it. A batch keeps the rows the Advice
column says to wait on, whether the calendar or the price decided it, but
starts them unticked with a muted "Advice: wait" line under the name, so the player overrules the advice deliberately; a row
listed on its own starts ticked. The live column's ▲ compares the
price with what the player's rule takes from the live asks, plus the My orders
tolerance, so the price "Use live" sets is never marked ▲. Select Listing
review in the living styleguide's Data state control for a row in each state.

## Motion

The desktop shell and the hosted site move the ink they already have. [motion.ts](../frontend/src/ui/motion.ts)
owns all of it and `data-motion` on the root marks it as on. Gaming Mode, the
reward overlay and the in-game notice stay still.

The site uses the shared moments only: the waiting line, prices uncovered when
they land, the ink block on tabs, row glide on the ducat table, dialogs,
fold-outs, checkboxes, button ink and hover fades. Prerendered words are readable at first paint, so nothing covers
them, and no section waits for the reader to scroll to it.

| Moment | What moves | Length |
|---|---|---|
| A visitor picks an item or a range on the market desk | Its chart draws from the first day to the last | 260 ms |
| A choice changes (sidebar, `.ui-segmented`, tab lists) | The ink block stretches to the new place, front edge first; between wrapped rows it slides without stretching | 240 ms |
| A view opens for the first time this session | The title decodes, rails draw, panels unroll; trend lines and bars draw with them | about 0.5 s |
| A view opens again | A short fade | 130 ms |
| Data replaces a placeholder | Rows are uncovered from the top behind one line | up to 340 ms |
| A wait passes 400 ms | One thin line runs on the title rail | while it waits |
| A scan changed something | One line crosses the view and the dot grid lights behind it; figures that changed roll and invert, then settle | 520 ms, marks up to 900 ms |
| The player sorts, filters or turns the page | Rows glide to their new place; rows new to the page fade in | 240 ms |
| A listing went out | Ink crosses the pick and leaves its receipt, once the review closes | 430 ms |
| A dialog opens | The rail draws and the body unrolls | 260 ms |
| A fold-out opens or closes (`details`, or a `data-fold` box and its button) | The box unrolls or rolls up by height and what is below moves with it | 180 ms |
| Pointer over any other button, link or fold-out title | Its hover colours fade in; tabs, segments and the sidebar stay immediate | 110 ms |
| A checkbox is ticked or cleared | Ink fills the box from the left, then the tick draws; clearing drains it | up to 210 ms |
| A Calendar kind is shown or hidden | Its filter's tone edge grows or drops, and the Board's tiles glide to their new place | 240 ms |
| Midnight on New Year's Eve, with the app open | Square ink sparks burst over the window, shrinking as they fall; they ignore the pointer | about 5 s, once |
| Pointer over an inverting button | Ink fills from the left and drains to the right | 110 ms |

- The screen holds its final state before anything plays. Each piece is an
  overlay that ignores the pointer and removes itself, so a dropped animation
  leaves the finished screen and every control works from the first instant.
  Three things move themselves instead of an overlay: a dialog's unroll, a
  fold-out's height, and the ink inside a checkbox or button. A fold-out that
  closes rolls up empty, because its content is already hidden. A dialog that
  closes on a click outside it (the item picture viewer) opens without it.
- A panel on its way is covered by its outline and placeholder rows, never a
  blank: a blank reads as "no data".
- Changing the window's width settles everything at once.
- A view hidden behind another never plays: its data is simply there on return.
- Nothing new runs at rest. The app sits beside a game. The one exception is the
  seasonal look: its lights change every 1.6 s and its snow falls, only while
  the app's own window is focused.
- The block follows the saved mark (`aria-pressed`, `aria-checked`,
  `aria-selected`, `aria-current`), never a click, focus or arrow key. A choice
  that saves first moves once it is saved; a refused one does not move.
- The scan sweep means new data and is used for nothing else. It compares the
  figures once quantities are checked and prices are in, and a scan that
  changed no figure plays nothing. Rows still keep their order until Re-sort.
- Only a figure that changed rolls. Prices in a listing review, warnings,
  errors, banners and toasts appear at once.
- An empty or failed answer stops the waiting line and shows its message, with
  no sweep, because no data arrived.
- A report picture settles running motion first (`settleMotion`).
- Reduced motion and forced colours play none of it.

The living styleguide stays still because only the two shells turn motion on;
see it in the desktop preview. `tests/browser/motion.spec.ts` and
`site-motion.spec.ts` check these rules. A new moment needs a state it
makes clearer; add it to the table, or leave it out.

## Keeping and quantity status

These follow One meaning per colour: red (`--bad`) for invalid data and
blocked calculations, dashed amber (`--warn`) for incomplete estimates, and
green (`--good`) for successfully applied keep rules. Green does not certify
listing readiness. Staying logged out, keeping an item, or having no crafting
goal is neutral ink. Pair color with explicit text. Error notices use a red
outline and restrained tinted background in both themes.

Show one primary quantity failure and its recovery action. Suppress derived
failure notices and ordinary “no picks” messaging while calculations are
blocked. Keep settings appear as a one-line “What I’m keeping” strip under each
view’s title and stale-data notices (Sell, Trade Session, Set picks, Baro);
failures surface as notices above it rather than by expanding it. The editor is
a keyboard-contained dialog, and the complete quantity table is opt-in. The
editor has one save model: nothing applies until Save keep rules, which stores
the copies of every item, whether ranked copies are kept too, the crafting goal
and the item rules together or not at all, and Cancel or Escape discards all of them. It is the only place that
changes what is kept: the Sell filters, the keep suggestion and every blocked
listing lead to it with Change what I keep or their own button, and no filter
chip clears a rule. Choosing an item is the rule: it joins the top of the list
at once, with the cursor on its quantity, at the smallest number that keeps one
more copy than is kept without the rule. When every copy owned is already kept,
it starts at the most copies a rule can keep, which is the copies owned less
leveled ones and set parts: that changes nothing now, as its row says, but the
picked item stays kept if Copies of every item drops. Only when leveled copies
and set parts take every copy does it start at 0, with a note that says so, and
Save stores nothing for it; keeping more than is owned reads as a conflict.
Until the player types in it, that number follows a change of the set or of
Copies of every item. Choosing one that has a rule only leads to that quantity,
unchanged. The number is what is kept of that item, not an addition: the larger
of it and Copies of every item applies, the editor says so with one example
above the list, and a rule the every-item count already covers says so on its
row. Under Copies of every item sits one checkbox, Also keep ranked mods and
arcanes, off until the player ticks it. Off, neither number protects ranked
copies, of which only those in use are kept. On, as many ranked copies of each
mod and arcane are kept as well, all ranks above 0 together: the ones in use
first, then the highest ranks. Unranked copies are counted apart and keep
exactly what they keep with the box off, so ticking it never offers a copy that
was kept; an item rule keeps unranked copies only. The sentence under the box
says which holds, in full ink, never as a muted aside; ticked while Copies of
every item is 0 it says that nothing ranked is kept until the number is 1 or
more. While it is on and the number above 0 the strip reads "1 copy of each
item, plus 1 ranked copy of each mod and arcane". 0 or Remove lets a rule go. Enter in
a rule’s quantity goes back to the item search for the next one and never saves; a
held Enter does nothing. A quantity that is not whole keeps the dialog open with the reason
under its row and focus on it; a save the app refuses scrolls its reason into
view. Save closes the editor once the rules are stored and does not wait for the
quantities, which read Checking quantities while nothing is offered. A saved
goal that stopped resolving does not block the other rules, and neither does a
rule for an item the market data dropped, which stays listed with its quantity
as text, a note that it is not on the market now, and Remove, and is no conflict
in the Keep status; only a newly chosen goal or rule must resolve. The editor
opens on the stored settings themselves, not on the quantities, so it is
complete while warframe.market is slow or unreachable, and one unreadable
setting never hides the other. If the store does not answer it shows only a
retry and Cancel. A stored count that cannot be read shows as blank, never 0,
until the player enters one, with that reason under it. A stored choice for
ranked copies that cannot be read holds listing the same way and opens ticked, the
side that keeps them, with its reason under it. Item rules and a
crafting goal that cannot be read give way to a bad-toned notice that names
both; saving leaves them alone, and only its checkbox shows empty fields to
replace them. Each is said once in the dialog, not again as the quantities' own
error. Check them in `?preview-desktop&sample=protection-count-unreadable`,
`sample=protection-ranked-unreadable` and `sample=protection-rules-unreadable`, the dropped item in
`sample=protection-item-dropped`, and the editor itself under Keep editor in the
living styleguide's Data state control. Show actual saved minimum-copy settings,
automatic leveled exclusions, and crafting/item rules. Never advertise a
last-copy default that is not enabled. Missing data stays unavailable; scan-only
quantities are estimates before existing listings.

While nothing at all is kept, Sell shows one card that says so: Nothing is
being kept, the app may offer the last copy of anything, and dismissing the card
leaves it that way. It never reads as a protection already on, and it waits
until the count and the rules are known. Its button opens the editor with Copies
of every item at 1 and a line saying that is a suggestion, not saved yet; Cancel
stores nothing. Check it in `?preview-desktop&sample=protection-nothing-kept`.

## Preferences and page rhythm

Before the first scan, the desktop page leads with the scan action beside its
pitch, with the privacy line directly under the button; Settings, Notifications
and a More menu (updates, feedback, project links) sit in the header rather than
the page body. Sections that are one part of a longer page (Meta Drift on the
hosted and first-run pages) show their top ten with an in-place Show all; a
search lifts the limit, and the dedicated desktop view shows everything.

The site's strip names its links in the order the landing runs (Desktop app,
Guides, Questions), then GitHub and Support, the page on helping the project.
That page leaves out the selling-guide links, and a page that loads no market
leaves out the market's age, which would only be the build's. Below 35rem the
strip keeps two rows: the brand beside the market's age, then Baro's countdown
beside one Menu ▾ holding the links; the tagline gives way there. Below 23rem,
where the brand and the age no longer share a row, it takes three: the brand
beside Menu, the age, then Baro. Without a market it is one row. The menu is a
native disclosure, so it works without JavaScript; with it, Escape, a click
outside or focus leaving closes it. While the snapshot loads the strip holds
its final height, so the page does not move when the age arrives. Every page
writes the snapshot time as the desktop app does ("2026-12-15 09:29 UTC").

Market search ranks a name holding the query as a whole word first, then one
starting a word, then a match inside a word, each by volume, so "prime" lists
Prime sets and parts before Primed mods. It shows the best twelve
(14 on the hosted desk) under a header that counts every match ("12 of N
matches"); Browse all pages through
them 50 at a time, the header then counting every match. Enter in the field moves to the first result, and opens a
lone match only when it has a page on this site; on the hosted desk, Enter
opens the first result's price story instead. Its columns follow the
movers' order (Item, Avg, Δ, Trend, then the book), and number columns size to
their content so no figure is cut.

The hosted landing opens on one statement in the reading face
(`--text-statement`; no hero, image or display numerals), then a large search
field, then the market desk, which is the page. The desk is one panel: tabs
for its lists (Sell now, Better to wait, Rising, Falling, Vaulted, Baro's
stock), a table on the left and the chosen item's price story on the right.
Picking a row, or moving through the names with the arrow keys, changes the
story. Below 48rem the story opens inside the table, under the row that was
tapped, and nothing is open until then. Search results replace the list and
open the same way; choosing a tab clears the search. Lists stop at 14 rows, about the
height of the story beside them, and a list's note sits on the panel's foot. A list without rows has
no tab.

The story runs in one order: name, likely sale price, what it sold for lately
beside its usual price, the advice in a sentence, the week or year against the 90-day median, the 90-day range, the
book, the set against its parts, and one filled action that leaves for
warframe.market. The advice and both advice lists are the desktop's own answer,
published in the snapshot (`sell_board`); a snapshot without them shows neither
rather than advice of the site's own. Once the prices are stale their age stands
beside the advice, and after a week the advice is withdrawn: its reasons are
dated. A mod or arcane is tagged unranked, and its story
names the full-rank price when there is one, because every figure and the advice are for an unranked copy. Only "Sell now" is green: a rise is not a
verdict. The price is the app's value (`domain/sale-value.ts`), in the lists,
the parts, Baro's ratio and the sample alike; an item under five sales in 48
hours carries the slow-to-sell tag and shows no change, since one odd sale is
no price move.

Below the desk, each once and short: the desktop app (one claim, two download
buttons, the ban question, a sample inventory at real prices, and Install &
verify folded), Coming up beside Selling guides, and three questions with All
questions. Coming up lists the next three dates that move prices; Baro's
countdown stays in the strip, with the page's one general warning about old
prices.
Meta drift, Riven dispositions, the full calendar and Community usage fold into
one More market data row that opens one panel at a time under it. A link to a
folded section (`#calendar`, `#community-usage`, `#trust`) opens it, however
often it is followed. Community usage is one line while counts are unavailable.
A failed market load says so with Retry and leaves the app, guides and
questions in place.

Settings and FAQ use a bounded 64rem reading width. Every other view, Set
picks, Relics and Routines included, uses the workspace width, so the right
edge does not move between views; prose inside a panel caps its own line
length. Ranked lists are tables: Set picks (a Do column, a Plat column
and the 48h volume of what the row sells aligned; a complete set's row says
Sell sets or List parts by the set-or-parts answer, every row names the parts
it lists and the copies it keeps back for the set, and
shows the set's advice only when it sells or completes the set; without a
set price there is no verdict, and the row just lists the parts; "+" marks a
completion gain only, and the To list total leaves those and Wait rows out) and Relics (one row per relic, the refinement ladder as
four cells on one scale with the chosen rung inverted, picked only for a crack
or refine verdict; the Or sell price is green when selling intact is the
advice, and a thin "rewards moving" count is amber). Under a Sell intact or Refine decision a quiet text button
reads "I'll crack this one anyway". It speaks in the player's voice on
purpose, in every language: the player overrules the advice, the tag reads
Cracking anyway, the Intact rung is picked, the row and the Expected total
count the crack, Why keeps the original advice, and the same button turns into "Fine, sell intact"
(or "Fine, refine") so focus never moves. The choice is kept per relic on this
device. Expected is what the row's decision brings: a refine counts at its
refined value less the plat per trace it had to clear. The Expected total leaves
out relics to sell intact that are slow to sell, since a buyer may not turn up;
their sum stands beside it as "If they sell +600p", only when there is one. Relics ranks by one solo crack; the rail's Per crack / Whole stack choice
ranks by the Expected column instead, is remembered, and the lede and the rail
name the order in force. Overruling a decision leaves its row in place, with the
button under focus, until the player next opens the view or presses an order;
then the row stands where its plain crack ranks it.
Do in Set picks is the row's instruction as a button: it opens Sell's listing
review with the named parts and quantities, and is disabled, with the reason as
its tooltip, until quantities are checked (the view header then carries that
check). It never contradicts Sell: a row names what Sell would not hold and
says which of its items wait and why, and one whose every item waits reads
Wait over a quiet List anyway. Its Plat, its place, the parts it names and the
To list total count what it says to list, so a set or a spare that waits is in
none of them. A row that waits, a set to complete included, stands after all the
others, however much it is worth, with its figure muted, and adds nothing to
the total.
The review's note on a row to wait on says whether it is ticked. Complete set stays plain text, since nothing is
listed yet.
My orders is one listings table: listing health is a
column and a row state with each fix beside the item, and Live ask and bid are
always reserved so a live check fills cells rather than moving controls. A
listing that sells copies the keep rules hold offers Keep rules beside Set
qty, since keeping fewer is the other fix, and Keep rules alone when the rules
leave no copy to lower to; it opens the Keep editor as Review the goal does.
Gaming Mode's Orders row does the same with its one action. While the crafting
goal does not resolve, such a row offers nothing, since no saved rule can
change it.
A price drift read from the market snapshot is not a fix either: the cell
says "may be above market" on the dashed `--warn` edge, the row has no action
edge and does not count as needing a fix, and its button is Check live. Only
a live check's verdict offers Reprice. It is judged by the player's own price rule,
tolerance and muted checks, as the live check is, so it never questions a price
that check would accept; with a price rule of their own it reads "may be above
your price rule" and its tooltip names the rule. Hint and verdict both read the
figures of the version listed (a relic's refinement, a fish's size, blueprint or
crafted); one the snapshot does not price, such as a radiant relic, gets no
hint, and only the live asks for that version judge it. A live check that
warframe.market answered for some listings only, or none, never reads as "no
issues": the panel line and the activity cell say how many live prices are
missing, those rows keep their snapshot hint or say "live price not read", and
a listing with no price to judge it by says "no price to compare" in Health.
Gaming Mode's rows carry the same two texts.
What a listing holds is the desktop's verdict on it against the last scan.
A verdict the app can vouch for (it watched every trade since the scan) is a
fix, with the ink action edge on its row. One it cannot is advice: the
health cell says "may" ("may be more than you own") in dashed amber, the row
takes the caution edge instead, it takes no bad tone, its reason ends by asking the player to check
or scan again, and it offers no one-click fix and no Keep rules; Gaming
Mode's row is then one to read. A listing that sells ranked copies the player
keeps is advice too, since the scan can miss ranked copies, but the keep rules
are its whole reason: it offers Keep rules, on the pad as well, and does not ask
for another scan. A listing above rank 0 that lists more than
that rank's free copies is always advice ("more than this rank's free
copies"), since the scan can miss ranked copies. When no listing could be
measured, the panel line says why ("quantities not checked: …") rather than
calling the listings fine. When only some were - the others listed or raised
since the scan - it says "quantities checked for M of N listings", beside
whatever else the line reports, and the Keep status says the same count; a listing no scan measures (rank 0 of a
ranked item) counts in neither. The Keep status follows the same split: listings
past the copies owned on a vouched scan are a warning and "Some quantities
need review"; on a scan the app cannot vouch for, or when they
sell kept ranked copies, they are a neutral notice pointing to My orders and "Some listings may need a check"; while no listing
could be measured the status stops short of Applied, and when the game says
the inventory changed since the scan both say so and ask for a scan ("Inventory
changed since your last scan - scan to check listings"). The trade card before
a trade adds that reason only when it has something else to say, so a mission
return brings no card of its own. Trade Session still leaves out an item
listed past what the last scan leaves for it when no verdict judges it. Gaming Mode's Orders line
counts only what one press fixes as needing a fix, the rest as to check.
Muting a listing problem in Settings quiets My orders and the trade check
only; the Keep status still counts it, since it answers whether the keep
rules hold.
A listing's rank and variant follow its name in muted text ("· rank 5",
"· large"), there and in Gaming Mode's Orders, and the names of the desktop
row's delete, visibility and price controls carry them, because two listings
of one item can differ by nothing else. Sell and its listing review follow the same rule: unranked copies of a
ranked item read "· rank 0", and copies the scan found at the top rank the
snapshot prices are a row of their own ("· rank 5"), priced by that rank and
listed at it; the listing review shows that rank after the name as text, with
no edit and no Rank column, so a send never names a rank the scan does not hold. Their Own cell says how many are in use ("1 in use": equipped
in a loadout, or the scan could not tell), and those are never offered; the
keep rules apply to unranked copies only, unless the player also keeps ranked
ones, and a spare then held reads as kept beside them. A muted line under the
name says where they are, so nobody searches the arsenal to trust it: "In use
on Saryn Prime, Wisp and 4 more", the operator's and drifter's loadouts by
those words, and "1 copy the scan couldn't place" for the rest. Past three
names the last becomes a count, and a quiet underlined Show all opens the
whole list in place (Show fewer closes it); the in-use tooltip, there and in
the listing review, names every loadout. Ranks in between have no
market figures, so they get no row. A fish size priced apart is a row of its
own ("· large"), with the sell count it shares with the fish's other sizes.
Check them in `?preview-desktop&sample=sell-ranked` and
`?preview-desktop&sample=sell-sizes`.
Analytical tables fit their pane (Fitting tables). Long histories (Ledger trades,
Rivens, Notifications) show 100 entries a page through the shared
`Pager.svelte`: the range shown, Prev and Next, and the page count, under the
list. A page change brings the list's top back into view, and narrowing a
list returns to its first page. Settings includes notification preferences within the same column.
Settings is ordered by how often people return to it. A status strip leads,
linking the automatic-scan, overlay and account state to their sections,
followed by section links. Then come the everyday sections (Automatic scan,
Selling, Relic reward overlay, Notifications) and the set-once sections
(warframe.market account, Appearance, Updates, Privacy & sharing). Each
section is one titled panel (`SettingsSection.svelte`) whose rail ends in a
Show/Hide toggle with the disclosure glyph; a folded section keeps only its
rail, and its rail actions fold with it. The folded set persists
(`settings-collapsed`), every section starts open, and a summary card, section
link, view-picker entry or deep link unfolds the section it points into before
scrolling there. Folding hides the body rather than unmounting it, so a draft
or a pending save survives. Selling holds the suggested-price rule: a basis
(lowest ask, average of the 5 or 20 lowest asks, 48-hour average, 90-day
median) and a whole-platinum adjustment from -50 to +50, with a worked example
on a 20p figure. My orders judges and reprices sell listings by it, the
listing review prefills and prices live clicks by it and judges ▲ by it plus
the My orders tolerance, and both name the rule
wherever the default would say "the lowest other ask". Either reads the live
book "within reason": an ask under a third of the median is skipped for the
next one, the shown ask carries a `*`, and its tooltip names the skipped ask. No price
fix on My orders or Gaming Mode's Orders goes under 5p a copy, this app's own
minimum and not warframe.market's: a listing already at it is not flagged, one under it is not called
underpriced while the market sits under it too, and one above it over a
cheaper book or rule is told to come down to that minimum, in words that say
which of the two fell under it rather than naming a price the app does not list at. Status comes
before the controls that change it. Troubleshooting detail and full privacy
terms sit in disclosures, and diagnostics open with their warning in view when
enabled. Privacy & sharing opens with the sharing scale and ends with the problem history
(`DiagnosticsSettings.svelte`), whose text says whether the sharing level sends its codes: its count, a
disclosure listing the entries, and an inline confirmation before anything is
deleted. Turning it off asks too when there are entries to lose, and the box
changes only once the app has answered. The diagnostics report (Report a
bug and the crash notice's Review report) previews everything it will carry, as
Something broke does in Point and report. Recent problems have their own checkbox, shown only when
there are some, and problem signatures (`area.code`, plus any HTTP status) are
listed as code above the preview. Copy report says in a polite live region
whether it worked. An entry for a run that left no sign of closing says
TennoWorth didn’t close normally, never that it crashed, because a forced quit
looks the same.

The sharing scale (`SharingScale.svelte`) is one ladder for everything the app
can send by itself: Nothing, Daily count, + Prices, + Diagnostics. Each level
includes the ones before it. The chosen level is the ink inversion, included
levels keep a filled square and the others an open one, so the state never
depends on colour. It is a radio group whose arrow keys move without choosing,
because choosing sends data: Enter, Space or a click chooses. It stacks into
one column when narrow. With no level chosen, no option is marked, including
when an older choice matches no level; a sentence then says what is shared.
`SharingKinds.svelte` lists each kind under it with Sent or Not sent and its
full description, on or not, so a player reads what a level sends before
choosing it. Settings and the one-time question (`SharingPrompt.svelte`) use
the same two parts. A kind that is on but cannot send, because a stored record
is damaged or the problem history is off, says Not sent and why, and the status
line says so too. A damaged record gets one error with a Start fresh button,
which repairs it without changing the level. After a failed save, the text says
whether what was stopped stays stopped after a restart, and stays until the
level is stored; Try again saves that lower level, never a higher one chosen
since. The mark (`aria-checked`) moves only once a level is saved: not on a click,
not while it is being saved, and not for one that was refused. A lowered level
that only the fallback file could keep counts as saved. A level never gains a new
kind silently: old consents keep their meaning and get a row of their own, as riven sales do.
Text about delivery names Cloudflare, where the encryption ends. Select Sharing scale in the living
styleguide's Data state control.

After a panic, `CrashNotice.svelte` offers Review report once. It uses the
`general-banner` pattern without a toned edge, says this report has not been sent, and
opens the normal Send feedback preview with focus on Report a bug, since the
player asked to review a crash report. It waits until startup has looked for
the saved scan and stays out of trading and listing review. It may appear on
first run, unlike other prompts, because the first scan can be what crashed, and
it doesn't count against their limits; no other prompt appears in that launch.
Either button moves focus to the view. Select Crash notice in the living
styleguide's Data state control.

When a view cannot be drawn, a bad-toned notice takes the place of the
workspace's content, with Try again and Report a bug, and the sidebar and status
strip keep working. Try again, or opening another view, mounts only the view on
screen, so a broken hidden view cannot fail it again. Try again moves focus to
the workspace. The desktop preview takes `&sample=crash` for the notice.

If the app cannot start at all, a plain English page says what to do
(`adapters/startup-failure.ts`). It is the last safety net, so it uses no
component, store, market data or text catalog, and the theme's tokens only when
the stylesheet has loaded, with system colours otherwise. From top to bottom:
what happened, Try again with the focus, the update when one is known, and the
download and report addresses, always there as selectable text. The update is
one button that reads Install update, Installing… and then Restart now, beside
a polite status line, so it never drops the focus or takes it from Try again.
It downloads on a click, or by itself when Automatic updates is on. On Windows
the installer then closes the app and opens it again, so the page says so before
and during the install; on Linux it restarts only on a click. An update that a
later check no longer finds is taken away.

A start fails when the shell cannot be drawn, or when one of the effects that
run right after drawing throws. An error after that is an ordinary one: it never
brings up this page or marks anything. A failed start marks the page it was
opening. The next start opens Sell instead and says so once
(`SkippedPageNotice.svelte`, a `general-banner` with Dismiss, in both layouts; in
Gaming Mode Dismiss hands the cursor to the section's marked default, else its
first row, else a Retry or Reload market when nothing else leads on, else its
heading, never to List all picks or the hidden listings' buttons),
and only then is the stored page replaced. Try again skips the page even when
the mark could not be saved. A quit, a crash while running, a slow start or one
cut off by a reload marks nothing. Select Skipped page in the living
styleguide's Data state control. `failure-recovery.spec.ts` covers all of this,
and starts the app on every page it can store.

The inbox's settings link opens the page at Notifications. Category
preferences are a table with Inbox, Popup and In game columns, and each
category's timing sits under its name. In game is offered only where it is
worth interrupting play (price watches); other rows leave the cell empty.
Pausing popups pauses In game too. Settings → Updates and the update banner read one
shared update state: a check from Settings offers Install update and then
Restart now in that row, with install failures beside it, so nobody has to
scroll back to the banner. Below it, Automatic updates is an ordinary labelled
checkbox row, off by default: until it is on, nothing downloads before the click.
`.ui-setting-row`, `.ui-setting-copy`, `.ui-setting-control`, and
`.ui-setting-check` align labels, help text, and controls; they stack below
760px without remounting the controls. `.ui-section-group` separates related
options, and `.ui-panel-footer` groups actions and supporting details.
`.ui-summary-strip` presents comparable totals without nested cards.
These patterns are demonstrated in the living reference’s Aligned preferences
section. Watches separates creation from monitoring, then lists Bargains:
leads from the snapshot (a flip or a cheap ask) whose Live cell says "not
checked" until Check live confirms or retires each one, so a stale lead is
never shown as current. Ledger separates totals,
listing automation, and trade history. Top picks labels its decision facts
independently of the inventory’s optional analytical columns. A pick the prime
calendar ranked first leads its reason with that event and puts the price move
second, short (“Unvaulted 13 d ago: supply is growing · down 14%”); every
other pick words its 90-day move and names a running reprint after it. Each pick names
the trades it needs in the lot its listing goes out in (a bulk item the
largest lot of up to six that divides its copies and stays within the lot
price limit, others one), and the head states how many of today’s trades the picks use.
Where they run out, a full-width “After the reset” row divides the picks
without reordering them; the picks below it are muted, stay listable, and the
row states their trades and lists the unlisted ones in one review (“List these
2 now”). Beside the head count, a gauge draws the day as one cell per trade
(the day holds as many as the mastery rank): filled for the picks, outlined
for the rest still free, faint for trades already made. It sits on the title
rail, so its cells are drawn in `--rail-fg`, never the accent, which disappears
there in light. Planned and free cells reach 3:1 against the rail; those already
made are a tint below that on purpose, and the count beside them is in words. Without the rank there
is no gauge; without bulk status it draws only free and made. An unknown allowance shows neither the count nor the
divider, never a guessed split; an estimated one says “about”. Bulk status
comes from the warframe.market catalog, so while it is locked each pick shows
a range (“4–24 trades”) and there is no divider.

Scan-only guidance labels its heading and value as estimates and uses one
contextual notice explaining that current WFM listings are not accounted for.
Keep posting actions disabled until listing quantities are checked, with a
separate “Check WFM listings” action. Missing protection data is unavailable,
never a zero-valued estimate. With partial coverage, label totals as known
estimates and state how many items are excluded. Set picks and Baro must also
show unavailable quantity states. Baro's ducat total counts only the copies free to
scrap, and the Ducats preset it opens shows those same copies: rows whose every
copy is kept or listed leave it, and sets give their parts back, since Baro
takes parts. Copies that make a set which sells better whole are counted and
said to be such, in Baro's line and under the part's name. Top picks, the bulk
list and the review offer only the copies beyond them (one set and five more
Links offer five), and the review takes more by hand. One line under the
review's row says how many copies the set needs and that listing them breaks it,
and turns into a `--warn` caution once the quantity reaches them. A part with no
copy beyond them is no pick, no deal and not in the bulk list; List under its
name is the way to list it anyway. None of these parts is offered while the set
count is unknown: a recount keeps the last one, and a failed count is the
calculation error with Retry.
The button says when it also puts Min owned back to 1. With nothing free, both say the rules or listings hold the copies
and offer Change what I keep. An empty view never blames the player for what something else hides. Hidden
by the keep rules or a listing (Set picks, Ducats, the no-picks card) offers
Change what I keep; hidden by the view's own filters offers Back to Default, and says so when that
also puts Min owned back to 1;
could not load says so with its retry (Set picks and Trade Session show the
market's own); only then may it say the player has too little. A batch with no
data has no "0 listings" line, and My orders' filter counts are a dash until
the listings are read, as is Issues until something checked the ones to sell. Imported backups can show protected estimates,
with a Scan game action before posting. A blocked review explains why and keeps
price/quantity edits while the user rechecks requirements. Failed allocation
offers Recheck protection; a review tied to an older scan offers Close review
so a new batch can be prepared. A crafting goal whose set the market data no
longer resolves blocks listing only: guidance stays, as estimates that keep
the parts the set still names, a bad-toned notice above the keep strip says
so, and the listing action reads Review the goal and opens the Keep editor.
In Gaming Mode it shows the desktop layout for the editor without saving that
as the player's layout, and from a view without the keep strip it opens Sell.
The editor labels the saved goal "recipe unresolved" even while the market
still lists its set, since choosing it again cannot save; the notice asks for
another goal or none. The listings estimate note stays away in this state, and
the order totals stay, since the orders were read. Check it in
`?preview-desktop&sample=goal-unresolved`. Hide prior listing
totals when current listings are unknown. The living styleguide includes an
Estimates state.

The page ground is a 14px dot grid in `--dot` on a bounded repeating tile.
WebKit can stretch a page-sized gradient raster on long surfaces even when
computed CSS matches Chromium, so keep the tile bounded and verify the actual
rendering in both engines when changing the pattern. The page and the
workspace each paint the pattern over an opaque `--bg` of their own, never on a
separate layer behind them, which would cost their text its sharp edges. In the
workspace the dots stay put while the content scrolls (the default
`background-attachment`): with `local`, scrolling dropped frames in WebKitGTK. `--grid` and `--hatch` remain for the
calendar's weekend and out-of-month cells.

### Visual and compact lists

Settings → Appearance → Item lists chooses how desktop item lists draw, saved as
the `display` setting and stamped on `html[data-density]`. Visual, the
default, puts a 28px item picture before the name and uses `--row-cf` rows on
Sell. Compact hides pictures and keeps `--row` rows. The Sell count bar
repeats the choice beside Columns. Pictures are an ink duotone (multiply on
paper, screen on the dark bench) so they never read as colour beside the
data, and a missing picture keeps its slot so names stay aligned. The hosted
site has no setting and draws no pictures.

A list picture is a button (Show the picture of …) that opens the picture
viewer; the name beside it stays the warframe.market link. The viewer is one
modal `dialog.cryptobox` mounted by the desktop shell: an "Item picture"
rail with Close, the large picture on a `--panel-2` stage, then the item name
in the body face at `--text-section` in a selectable box with Copy name
beside it, the item's game text in a selectable box (a description, and for a
mod or arcane with ranks a "Stats by rank" `table.tw` like the wiki's: Rank,
Effect, and Cost, or Capacity for auras and stances, with the max rank bold;
an item with one rank shows its effect "At max rank" instead), Copy description and
Copy both (each copies one line, as trade chat takes one), a polite status
line that confirms the copy (or says to select the text and press Ctrl+C), and
the warframe.market link. From 52rem the picture and the text sit side by side,
since a mod card is tall and its text short; below that they stack. An item
without text says so rather than leaving a gap. The name is never in the
uppercase rail, since it can be long. In the viewer the picture is the
subject, so it keeps its own colours rather than the duotone. Until the host
has the large size, the 64px picture stands in at 8rem. Escape, Close or a
click on the scrim dismisses it, and focus returns to the picture. Select Sell
table in the living styleguide's Data state control to open it.

### Fitting tables

Every table fits the pane it sits in, from 960px on the desktop and from
320px on the hosted site, in the same steps. `{@attach fitTable}`
([table-fit.ts](../frontend/src/ui/table-fit.ts)) on the table's `.scroll` box
measures and sets `data-fit`; shared rules in `app.css` do the rest.

1. Step 0 is the table as designed.
2. Step 1 narrows it: designed minimum widths and `fixed` layout give way, cells
   tighten, headers wrap, the item column keeps an 8rem floor (6rem on a phone)
   and other text columns 6rem, and names wrap beside their picture.
3. Each later step hides one more rank of columns. A table ranks its own
   columns with `data-drop="1|2|3"` on the header cell (rank 1 hides first);
   the rank reaches the body cells and `<col>` by position. Unranked columns
   never hide: the item, the quantity owned, the price and value a row is
   about, and the column that is the point of the table.
4. A faded line under the table names what is hidden ("Hidden to fit this
   window: Trend, Δ 90d.") and says widening the window shows it. It is text,
   not colour, and the Columns menu still lists the column.

Rank by what the decision needs: context and trends hide before prices, and
explanations before the numbers they explain (Relics hides its middle ladder
rungs, then Why, and keeps Or sell beside a Sell intact decision; its Why keeps
10rem at step 1, so the rungs hide before the reason breaks into a word a line
and the 1200px window shows at least five relics at 800px tall). Sell's
inventory table has fixed column widths, so it works the same steps out from
those widths instead of measuring; its columns carry the rank in `ColumnDef`.
At the default 1200px window only Sell's Trend hides; at 960px Sell keeps Item,
Own, Priority, Low ask and Stack value. A table that still cannot fit, such as
enlarged text, scrolls inside its own box as the last resort. `design-system.spec.ts`
checks every desktop view from 960 to 1920px and the hosted pages from 320 to
1440px for sideways overflow. Select Dense data in the living styleguide to see
the steps.

The fit reads layout straight after setting each step, so nothing inside a
fitted table may transition its size or spacing (width, padding, font size):
the fit would measure the step before and keep refitting. The reduced-motion
rule gives transitions `0s` for the same reason.

### Column definition

Row rules alone left columns undefined: a cell's header was found by
alignment, and a cell holding several stacked facts stopped reading as part
of a column. Three marks on a header cell define its column, and
`ui/table-fit.ts` copies them down to the body cells as it does the fit rank:

- `data-group` starts a group of related columns with a faint solid line on
  its left, from the header to the last row. Mark groups, never every column:
  Sell is item | holdings | priority | market | advice and value.
- A complete prime set the owned parts make is a Sell row of its own, tagged
  `set`, with its parts named in a muted line under the name and what they
  would sell for together under the set's low ask. Its Advice cell carries the verdict -
  `set` (good) or `parts` (neutral) with the gap on a muted second line,
  since a gap inside the tag would not fit the column - and the reason in its
  tooltip. A set that loses is listed only in the Sets view, with nothing to
  sell; a part a winning set uses reads `in set` once none of it is left.
- Every other Sell row has one answer, in the Advice column, decided once in
  native code (`sell_filter::row_advice`) for the cell, its sort, the Sell /
  Wait preset, the listing review, Top picks and Set picks. The prime
  calendar speaks first when it says sell now or hold, because it knows coming
  supply, and during a Prime Resurgence reprint: at its 90-day high the
  coming supply makes it a calendar Sell now, and otherwise it carries a
  verdictless `reprint` note so a dip never turns it into Wait; otherwise the
  price's place in its 90-day channel decides: near the high is Sell now, a
  dip near the low is Wait. Either needs the price to be at least 10% and 2p
  from its 90-day median, so an item that moves between 7p and 8p gives no
  advice at 7p. A price falling on heavy selling gets no verdict,
  only its muted reason, since fewer than half of those rise again within a
  month; no opinion leaves
  the cell empty, and "neutral" is never shown. The Advice sort orders Sell
  now, Wait, then the notes, the calendar before the price within each.
  The two verdict words are `--font-ui` 600 behind a small filled square,
  Sell now in `--good` and Wait in ink, each over a muted one-line reason
  (a calendar cause may take two), worded in the player's language from the
  advisor's cause and numbers; when the calendar holds back a price near its
  high, a muted line says the price alone would sell now. For now the tooltip
  is the advisor's full reasons in English; it is interim until those
  reasons are worded in the player's language too. The column keeps its reason through fit step 1
  and narrows to the verdict alone at step 2, with Trend, the reason moving
  into the tooltip, so the 1200px minimum keeps the columns and row heights
  it had. Wherever the column is not on screen (a preset or the Columns menu
  leaves it out, or a fit step hides it), and on a set row, whose Advice cell
  holds set or parts, the verdict becomes a solid tag beside the name, in the
  first of its two tag slots. Otherwise the name
  carries facts only, as dotted tags:
  `set`, vaulted, vaulting soon, relic and aug, and slow to sell only
  while the Vol 48h column, which says it under the figure, is not on screen. One
  Advice filter beside the tag chips keeps the rows that give one answer: Any,
  Sell now, Wait, falling or reprint, each with its count. It reads the same
  answer as the cell (`answerOf`), so a kept row never contradicts it: a part
  whose copies all go into a set says "in set" and has no answer in either
  place. The filter narrows the chips rather than adding to them, and the
  list and the chips each count the rows every other filter leaves, so nothing
  they offer leads to an empty table. The tag line's counts do not follow the
  list, the chips or the name search. An answer no row gives is not offered, but a picked one stays,
  at 0, until it is cleared. "falling" and "reprint" say what they mean under
  the word in the open list. A set's answer comes from one native call,
  `sell_filter::set_advice`, on the calendar's verdict and the set's own
  price position, so its Sell row, Set picks and Trade Session cannot differ;
  a set the snapshot does not price has the calendar's answer alone. A note
  shows its own word there too (reprint, falling).
- `data-key` washes the column the table is about, header included
  (`--col-key`, `--col-key-head`): Verdict on Rivens and Baro, Potential on
  Trade Session, Health on My orders, Margin on Bargains, the price being set in
  listing review, and the sorted column on Sell. At most one per table; a
  table whose point already sits beside the name (Meta Drift's Δ share) needs
  none.
- While the pointer rests on a cell, its column carries `data-hot`: a
  `--col-hot` wash and an underlined header, the column's counterpart to the
  row cursor. It is an aid for pointer users, so a column must read without it.

Narrow tables (Set picks, Watches, Notification settings) take neither line
nor wash; alignment and the pointer mark are enough there. Relics marks only
the two edges of its refinement ladder, since the chosen rung is already
filled. A column hidden by a fit step takes its group line with it. Keep one
fact per column: Rivens splits DE's band into a median column and a range
column rather than stacking price, spread and note in one cell.

Rivens leads with the best roll verdict (Sellable, Almost, Weak, then
unrated), keeps weapon order within a verdict, and offers the verdicts as a
`.ui-segmented` filter with counts; the header totals count the sellable
rivens. Every cell starts at the top so the weapon, verdict, first stat and
numbers share a line, stats list one per line with the sign in its own
gutter, and Comps and Check offer sit under the weapon and open drawers under
the row. The columns widen to their header, so a longer language is
neither cut nor split inside a word; `word-break: keep-all` holds Japanese,
Korean and Chinese labels together too. The table keeps the class `fixed` though
its layout is automatic: without it the shared item-column rule would widen all
four text columns.

With price sharing available, a quiet rating sits under each verdict's
reasons, above a dotted rule: "Verdict right?" with Yes and No. No opens a
`Select` of corrections, each the opposite of what the guide said about one of
that riven's stats, then Send. The week's rating replaces the question, with
Change. Players' reported price for the riven's weapon and verdict sits under
DE's range in ink, labelled "Players", so it never reads as DE's figure.

Check offer says where the offer sits in DE's range, that the range covers every
roll of the weapon, and to open Comps before accepting; Comps there is a button
that opens that riven's Comps and moves focus to them, and never closes them.
The open Comps are a region named after the weapon ("Comps for Acceltra"), and
one status line says what they are doing: loading, the sample, or that nothing
matched. The button and focus keep working while they load; only another
riven's fetch holds it. Refresh sample, and a Try again that works, move focus to
the region, since the button pressed goes; a load that ends after the player has
scrolled away does not scroll back. It
never calls an offer fair, low or good; for a sellable roll it adds that the
roll may sell for more, wherever the offer sits. Players' prices follow as a
separate line (sellers, median, week, that reports are not checked, and whether
the sample is small or not recent) and change no word of the answer, because reports can be planted ([price-reports.md](price-reports.md)).
Check it in `?preview-desktop&sample`, `sample=riven-prices-none` and
`sample=riven-prices-old`.

### Row cursor and button hover

A hovered or focus-holding table row shows a 6px `--fg` square in its first
cell's gutter, drawn as a background layer so nothing moves. Secondary `.btn` controls invert to the
ink pair on hover, matching the selected state, except on a title rail, where
the inversion is the light bar itself and hover is `--rail-hover` instead.

### Point and report

Send feedback (the sidebar foot and the More menu) lets the player show what
is wrong instead of describing it, and sends it privately to the maintainer or
posts it as a public GitHub issue.

- **Point.** The window is frozen as a picture of TennoWorth's own webview
  (never the desktop or the game), taken as reporting starts, and marking
  happens on that picture, so nothing moves under the pointer. Hovering
  outlines the smallest thing under it (a cell, then its row, table and
  panel; `[` and `]` or the wheel step between them) with a dashed ink
  outline and its name; a click marks it, a drag draws a box, up to three
  marks, Backspace removes the last and Escape leaves. While a modal dialog is
  open only the dialog can be marked. Marks are ink outlines with a filled ink
  number square, never amber: a mark is not a caution. A bar at the top says
  what to do, counts the marks and offers Review report, which also works with
  no marks (the picture is then the whole window). When the picture cannot be
  taken, reporting goes straight to the review, whose notice says so. On Linux
  the marking screen and the drawer cover the window and never its transparent
  margin, and the picture and the window size leave that margin out
  (`windowRect` in `report.ts`).
- **From a row.** A right-click on any table row opens a menu (the shared
  menu shape: `--panel-2`, ink outline, offset shadow) with "This price looks
  wrong" for a priced item and "Report this row…"; either marks that row and
  goes straight to review. Escape closes the menu and returns focus to the row.
- **Review.** A drawer on the right (`dialog.cryptobox`, full height, the
  title rail with Mark again and Close) holds the type as a `.ui-segmented`
  choice (Wrong number, Something broke, Confusing, Idea), the cropped picture
  with Marked area, Whole window or No picture, Hide more (drag to black out
  more) and the blackout checkbox, the open reports about the marked item
  under "Already reported?" with Add to it instead, what the app knew about
  each mark as ticked facts in mono values, and a note. Something broke adds the
  app state in place, between the facts and the note, so choosing it never drops
  the marks or what was typed: a checkbox for the snapshot, another for recent
  problems when there are some, and a disclosure with exactly what goes.
  While ticked app state is still being read (1.5 seconds at most), Send, Post on
  GitHub… and Save the report are held and a status line above them says why, so
  nothing leaves that the review has not shown. The crop takes in at
  least 560px and no wider than 2.4:1, so one cell keeps its row around it.
  Last comes an optional Discord name for a reply, with help text saying it goes
  only with Send and is deleted after 90 days. The footer's fine print says who
  gets a sent report, with a link, How reports are handled, to the inbox guide
  for who else can read it and how long it is kept, then that Post on GitHub is
  public. Such details stay in that guide, not in the drawer.
  Save the report and Post on GitHub… sit before the primary Send, all off
  until a type is chosen.
- **Send.** The button reads Sending… and the fields are inert while the report
  is on its way. Success replaces the review with a Sent rail, the report code
  (the first eight characters of its reference, in mono) and Open Discord. When
  the picture did not fit, it says so and names the saved copy. A failure keeps
  everything in place: one `.err` alert says whether the report was refused,
  could not be taken now or could not be confirmed, and where the copy was
  saved; the button becomes Send again, and Post on GitHub… stays beside it.
  With a picture and no answer, the alert also suggests No picture, and a
  toggle for it stands left of the actions, because in a short window the
  picture's own choice is scrolled away. When a
  report already arrived but perhaps without the last changes, it gives that
  report's code and Send again sends this version as a new one. A report closed
  while it is on its way still gets its answer in a toast: what the inbox said,
  the code when it arrived, and the saved copy. A save that fails after closing
  is said the same way. Quitting while a report is on its way saves it in the
  reports folder first, with a line saying that it may not have arrived.
  Closing cancels a Post, and never a Save. These toasts
  are about something no longer on screen, so only a plain success fades, none
  replaces another, and they stand below the header, clear of each view's own
  corner. While a dialog is open it holds them: under the review's title rail,
  or in the corner while marking.
- **Names private by default.** Anything marked `data-report-private` is
  blacked out in the picture (a solid `--fg` fill) and its facts read
  "hidden (player name)", unticked and disabled: every other player's name
  (trade partners, buyers, sellers, riven owners, the price-watch offer,
  trade and price-watch notifications, toasts). Items, counts, prices,
  earnings and trades stay visible: they identify no one and are what a
  report is about. A view that shows a name marks it the same way, and
  `report-privacy.spec.ts` walks the sample views to check; a private column header hides its whole column, and
  private text inside a public cell is left out of the facts too. A row names
  its item with `data-report-item` (the slug) and `data-report-name`, which
  the issue and "Already reported?" use. "Already reported?" names each open
  report by its number, the item and the day it was reported, never by the
  issue's title, which anyone could have written.
- **Hand-off.** Post on GitHub… opens the type's issue form prefilled (Price
  looks wrong, the bug report or the improvement form), puts the reviewed
  picture on the clipboard, and saves the picture and the report text under
  Documents/TennoWorth/reports. The finish screen numbers the steps (the form
  is open, press Ctrl+V for the picture, press Create) and offers Copy picture
  again, Open it again and Show the saved files. When the app state does not fit
  the link, the issue keeps its problem codes and the finish screen says the rest
  is left out and offers Copy the whole report. Add to it instead opens an issue
  whose comment box a link cannot fill, so the note and figures go on the
  clipboard as text and the picture is a second paste, with Copy picture beside
  it. Save the report alone is for
  players without a GitHub account and offers Open Discord. When the browser
  cannot open, step 1 points to the link shown as text below, says which button
  restores the clipboard after copying it, and Open it again reads Try again.
  The steps never say the form opened unless it did.

- **On the site.** The hosted landing has no window picture: the page is
  public. A right-click on a market row, or a long press on a phone, opens a
  `dialog.cryptobox` report sheet for that row: the same type choice, the
  row's figures and the page's own facts as ticked facts, "Already reported?"
  from the same-origin `open-reports.json`, a note and the optional Discord
  name, then Cancel, Copy report (for Discord), the Post on GitHub… link, which
  opens the prefilled form marked Website, and the primary Send, which never
  carries a picture and fails and succeeds as it does in the app, except that the
  sheet cannot be closed while a report is on its way: a page has no folder to
  save the note in. The footer says how to reach it ("Wrong price? Right-click or
  long-press its row."). `site-report.spec.ts` covers both themes from
  320px.

Select Point and report in the living styleguide's Data state control;
`report.spec.ts` covers both themes and the narrow and short windows.

### Key legend

The desktop workspace ends in one sticky line listing the keys that work on
the view on screen: the search key where the view has a search field, the view
picker, F6 and help. It reads the user's own bindings and omits character keys
when they are disabled. Search, Go to and Shortcuts are buttons that do what
their keys do, for anyone who cannot or would rather not press the keys; F6
stays text. The line is a labelled footer, reserves scroll padding so focus is
never hidden under it, and is hidden below 900px wide or 420px tall, where the
sidebar foot's Keyboard shortcuts row takes over.

In `table.tw` the row rule is a solid 1px `--hairline` border. A border snaps to
whole pixels; a 1px background image does not, and Chromium drops it wherever a
row edge lands between two. A dotted rule costs about three times the raster
time on a dense table, so the rule stays solid. Cell fills
set `background-color`, never the `background` shorthand, which would erase the
row cursor on that row.

## Private announcement dashboard

The separate admin entry uses the existing view header, status strip, panels,
fields, notices and inline review patterns. Publication status leads; messages
and the editor sit alongside at wide widths and stack below 760px without
remounting the form. Appearance is in a footer disclosure. The preview reuses
`AnnouncementBanner.svelte`, the same banner rendered to users; notification
preview shows the prose with an explicit operating-system presentation limit.
Refresh, resizing and publication failures preserve edits, and unsaved edits
with any unresolved request survive the reload that renews an expired sign-in.
Switching messages with unsaved edits offers Keep editing or Discard edits in
place. Publish and withdraw each require a review naming their delivery
consequences; reviewing an edit to a published ID says who will not see it and
offers Copy into a new announcement for corrections that must reach them. The dedicated
admin browser suite verifies this styled surface in both themes and engines.
The status strip's last cell says whether the public site serves the newest
publication, in words with a good, warn or bad hue. Suggested drafts from the
game calendar sit in their own panel above the editor, one ruled row each
with Open as draft and Dismiss; the panel is absent when nothing is suggested.
An opened suggestion is unsaved edits, so leaving it asks first.
Official dates for the player calendar have their own panel below the editor:
published dates as rows with Edit and Remove, then a form whose fields are
labelled as event fields. Publish and Remove each pass through an inline
review that shows exactly what goes live; there is no draft.
These extend the existing review/continuity patterns without a new palette.

## Calendar

The Calendar is a desktop view and a folded section of the hosted landing
(`#calendar`, opened from Coming up or More market data). It shows dated things that move prices: official
DE announcements entered in the dashboard (devstreams, updates, Prime Access),
DE's in-game events (operations, alerts and game-wide boosters, under one
filter), the Nightwave season, Baro visits, Prime Resurgence rotations,
estimated vaulting, our curated notices and, when switched on, Darvo deals. On desktop it also
shows the player's routines: each list's next reset (daily, weekly, monthly
goals, from the Routines view's own reset maths) with what is still open, and
an Open routines action; a list with nothing open adds nothing, and the hosted
site never offers the kind. A routine reset and Darvo's daily deal are always
about a day away, so they never take Next up from the market.

Calendar is the only place that lists what is coming. Baro and Routines end
their live content with one muted "On the calendar" beside an Open calendar button
(`CalendarLink.svelte`) and never copy a date; Routines keeps its own reset and
Baro clocks. When dates running or ahead are known to touch held items the label
adds their count ("On the calendar · 2 dates affect items you hold").
Estimates, dates whose reach is unknown, kinds hidden in the Calendar and, on the
Baro page, the visit it already shows are not counted, and with none
to count it says nothing rather than "none". A `.ui-segmented`
choice offers three views of the same events, remembered per device:

- **Board** (default) leads with Next up: the soonest confirmed moment and a
  countdown. An event already under way counts down to its end, so a deadline
  reads as one. Tear-off tiles follow in This week, Next week and Later.
- **Month** is a wall-calendar grid. Multi-day events are thin rules across the
  days and single moments are timed lines; the chosen day's events sit in a
  panel beside it. When a week is crowded, notices and Baro get lanes before
  month-long events. On a phone a multi-day rule keeps its short title,
  ellipsized, since kinds share tones; a single moment shrinks to its square
  (dashed when estimated) and the day panel names it.
- **Lanes** puts one row per kind across eight weeks with an ink line for now,
  so overlaps read at a glance. A kind whose own events overlap, such as alerts
  running together, takes one more row for each, never drawing one over another. It scrolls sideways inside its own panel.

Each kind has a 3px edge in its tone (`--k`), set once in `app.css` by
`data-kind`. Kinds are not status, so the tones are ink, `--border`,
`--muted`, `--vault` and `--routine`, never `--good`, `--warn` or `--bad`.
Several kinds share a tone, so the tone only groups them and words name
them: each filter button carries the tone on its left edge beside the kind's
name, and one that is off loses the edge and fades to `--muted`; Lanes labels
each row, and month rules, the day panel and Board tiles carry the event's
title. An
estimated date is dashed and tagged "est.", never gets a countdown, and says
there is no advice until DE confirms it. Every event names its source (DE
worldState, Estimate, TennoWorth notice or Your routines, with a link for
notices). Times are
UTC, with the reader's own time beside single moments; a Board tile adds how
long is left ("in 3d", "18h left"). An event's detail says what the source lists:
how many items Baro brings or that his manifest is not out, a rotation's packs,
an event's rewards and credits. A tile whose reward list is partial, unread or
stale says so without being opened, the age in amber. Time left is rounded down,
so a tile never shows more than Next up's countdown. A rotation's title names its
Warframes and counts the rest ("and 4 more"). On desktop an event says how many held items it touches, weapons in a
Prime Resurgence included, on its tile and in its detail. "Nothing you hold is
affected" is said only when the whole list could be read: otherwise the tile says
"affects at least N", "scan to check" or "reach unknown" and the detail says why.
A rotation known only by its Warframes counts as an unread list, and a list from
DE with gear the app cannot match to an item is a partial one, for Baro and for a
rotation alike; cosmetics on it, weapon skins included, do not count. When relics
are all it could not match, the event says what is known and names the gap:
"Nothing you hold is affected, apart from a relic we could not identify", or the
certain count with "That leaves out a relic we could not identify" under it. The
rotation's text says what fresh supply does while she sells, never that prices
recover afterwards. The relics Varzia
sells touch held copies of the same relics. An event DE left
unnamed is listed, as "In-game event", only when it rewards something held.
Filters are labelled checkboxes. Darvo changes daily and never touches tradeable
items, so he starts hidden on the site; the desktop shows him, since no other
view does, and shows him once more to a player whose choice was saved while he
was hidden by default.
Select Calendar in the living styleguide's Data state control.

## Notification history

Curated market announcements use the notice with the ink action edge
(`.action-banner`) and general banner on the hosted and desktop shells: they are
news with a next step, not data to doubt. On desktop first run they follow the
scan introduction, so scanning remains the first action. They contain plain text, an exact
deadline in the message, a source link and Dismiss. Dismissal persists per ID
and is independent of notification read state. A scheduled message waits for
its start; an ended or withdrawn message leaves the banner region. Desktop
history keeps the original prose, source link and an explicit Ends/Ended time.
Market announcements have their own inbox/popup preferences. Select Market
announcements in the living reference's Data state control.

Desktop history uses `.notification-entry` rows with a raised unread surface,
explicit Read/Unread text, evidence, and navigation to the next step. Rows lead
with the title and category/read state; the exact local time has its own aligned
column beside the title, with the day and short date below. At narrow widths the
time moves below the title rather than into the message. History groups by local
calendar day, including Today and Yesterday, with the absolute date on each
heading. Day labels update while the view remains open.

Structured Baro notices separate visit context, value picks, and a three-part
ducat yield strip. Held stock names and the published schedule use disclosures;
keep-rule guidance and resale uncertainty remain visible. Digest rows align
item names/quantities with estimated unit prices, retaining inventory and price
evidence and exact timestamps. Stored prose is shown whole when structured
details are absent or unreadable. The shared `NotificationRow.svelte` owns this
presentation for the inbox and living reference; do not parse popup text into
facts. Toolbars wrap, with the unread filter and history count at the far edge.
Read entries retain full text contrast. Native delivery failures remain visible
in the inbox; a transient popup is never the only record. Category controls and
popup preferences use labeled checkboxes, with disabled states kept readable.
Long trade descriptions wrap, and row actions wrap without hiding their labels.
Select Alerts in the living styleguide’s Data state control for the production
row pattern and read-state toggle.

## Resizing contract

- The page must not require horizontal scrolling to reach ordinary navigation,
  notices, or actions. Tables fit their pane (Fitting tables); one that still
  overflows scrolls locally, with its last column reachable by keyboard and
  pointer.
- Essential item identity wraps. Truncation is only acceptable for secondary
  content when the full value is available through an accessible interaction;
  a hover-only tooltip is not sufficient.
- Let toolbars, status strips, headings, and mode groups grow vertically.
  Fixed single-line heights must not clip wrapped content.
- Base layout changes on available space and actual content. Test immediately
  around breakpoints, not only a few named device sizes. Do not turn tables
  into cards. Columns hide only through the shared fit steps, by each table's
  declared ranks and with the note that names them; never by an ad hoc media
  query. Choose columns by task as well: each Sell preset names its own column
  set, and the Columns menu lets people add or remove columns per preset, with
  a reset. When a column is the point of a table, leave it unranked and place
  it next to the item name (Meta Drift's Δ share).
- Account for short windows as well as narrow ones. Flex/grid children must
  not collapse whole panels, and sticky controls must not obscure rows or focus.
- Bound floating surfaces to the viewport and give their bodies usable scroll
  space. Critical validation, dismissal, and confirmation stay reachable.
  Floating panels must also sit above the shell chrome: test clicking their
  actions, not just their bounding boxes. A viewport-fitting Filters panel once
  had its close button intercepted by the header.
- Resizing and theme changes preserve selections, entered values, open review
  drafts, and logical focus. Do not remount an editing surface to change layout.
- Verify zoom separately from viewport resizing. CSS zoom is a useful stress
  test, not evidence of native browser zoom or operating-system scaling support.

## Readability and interaction targets

These are implementation targets, not a claim of completed accessibility
certification:

- Aim for at least 4.5:1 contrast for readable text, including supporting text,
  on its actual rendered background. Aim for at least 3:1 for essential control
  boundaries and focus indicators. Measure both themes and interactive states;
  token names and old stylesheet comments do not prove contrast.
- Never dim an entire informative row with opacity. Preserve readable text and
  use explicit state labels. Color communicates meaning alongside text or icons.
- Keep pointer targets at least 24 by 24 CSS pixels; prefer larger targets for
  primary actions and touch use. Compact visuals do not require tiny hit areas.
- All interactive controls have accessible names, visible keyboard focus, and
  sensible tab order. Focus must not be clipped or covered by sticky content.
- Modal surfaces contain keyboard focus and restore it on closing. Nonmodal
  popovers do not trap focus unnecessarily. Use established accessible behavior
  rather than duplicating incomplete dialog handlers.
- Motion only clarifies state and never delays work; the rules are under
  [Motion](#motion).

## Surface variants and exceptions

The in-game reward overlay is a separate surface variant. It shares the visual
language, but has game-relative placement, transparency, and timing constraints.
Do not apply opaque app-shell backgrounds or normal page scrolling to it.
Verify readability against representative game imagery and ensure its global
CSS cannot leak into the hosted site or main desktop window.

The browser-rendered reward overlay uses the `--reward-*` palette, scoped to
`html.relic-overlay-surface` in `app.css`, and keeps the app's meanings.
`--reward-good` marks the best plat pick (its edge and flag, with
`--reward-on-flag` text) and a live price; `--reward-warning` is the app's
dark caution amber, for a cached price and a low-confidence read, whose card
edge is dashed. Low confidence wins over the best pick, on the webview card and
the Wayland one alike (`tests/fixtures/reward-card-edge.json`); the price, the Best ducats flag and action edges are ink
(`--reward-fg`). Its dark translucent surface stays
stable in either desktop theme because game imagery determines the background.
Names and facts wrap; card width accounts for the user-selected scale before
transforming, so increasing scale does not widen a card beyond its reward slot.
The separately native-rendered overlay backend is not styled by CSS: changing
these tokens does not certify that renderer or live capture/game placement.

### Gaming Mode layout

Under gamescope (Steam Gaming Mode) the desktop app opens a controller-first
layout instead of the sidebar workspace (`desktop/gaming/`). It is a layout of
the same app: the same controllers, review dialog, sign-in dialogs and
settings store, so nothing done in one layout is lost in the other. The
desktop layout stays one choice away in its Setup section, and the choice
persists (`layout`).

- One fixed 1280 by 800 screen, read from arm's length: the root is 18px
  (`html[data-layout="gaming"]`) and every control is at least 48px tall.
  Text roles and tokens are the shared ones; only the root grows.
- Six sections in a title rail, in a fixed order: Sell now, Rewards, Orders,
  Watches, Ledger, Setup. LB and RB step through them; Menu opens Setup. The
  selected section's tab is the rail's inversion; a hovered tab takes
  `--rail-hover`.
- A pick in Sell now leads with what its copies are worth, the Stack value Sell
  shows; the line under it gives the count and the price the listing starts at
  ("×4 · lists at 8p each"), which follows the player's price rule. The rank,
  fish size or blueprint or crafted version follows the name in muted text and
  in the row's accessible name, as in the Sell table.
- Orders never opens a sign-in dialog, which would hold the pad on a section
  the player is stepping through. A locked session is opened quietly once per
  session; if that fails, the section says so and offers Unlock (the default
  for A) and Sign in again, or Sign in when there is no saved sign-in left.
  While the quiet attempt runs, Unlock reads Unlocking… and a press joins the
  attempt, opening the unlock dialog with its error the moment it fails;
  Sign in again is held until it ends.
- Orders checks live prices by itself when it opens. Its heading says "all
  priced well" only once a check has answered for every listing the player
  sells: until then it says "checking prices…", with no listings it gives the
  count alone, and a price nothing can judge (the player's rule has no figure for
  that version) reads "has no price to compare", here and in My orders, instead
  of a clean result. A check that failed, or answered for some listings only, is
  a bad-toned `.gm-notice` with Try again that stays through the retry.
- Watches lists each price watch as a row: its rule, today's price and when it
  last hit. A arms Remove and a second A removes; leaving the row disarms it,
  as Orders arms a fix, and Setup arms Sign out the same way. X checks every
  watch now. Adding a watch needs the item
  search, so it stays in the desktop layout and a tip says so.
- The status in the rail gives the scan's age ("Scanned 3 h ago"), and adds
  Last refresh failed until a scan works. Old prices take the desktop's warning
  above the picks, as a `.gm-notice.caution-edge`. A scan that failed or found
  nothing to trade shows the desktop's notice, with the reason, Retry scan and
  Dismiss, between the rail and the section on every section, because Y scans
  from all of them (`GamingScanNotice.svelte`); it stays through a retry, and
  when it leaves with the cursor on it the cursor goes to the section's next
  step.
- When the prime calendar advice fails, Sell now shows the desktop layout's
  warning and Retry above the picks, as a `.gm-notice`, since the picks then
  include rows the advice would hold. A section's first focus is its default
  control, the first pick, even when the picks arrive after the notice; Retry
  is one move up. Once the player presses anything, focus stays where they put
  it. Under the Sell / Wait preset the advice is the calculation itself, so the
  warning gives way, as on the desktop, and the failed calculation replaces
  "Working out what sells" in a bad-toned `.gm-notice` (`data-tone="bad"`, a
  `--bad` edge) with Retry. When no quantity is known nothing is worked out,
  so the block notice stands alone, without a wait under it. A failed market
  load is a bad-toned `.gm-notice` with Reload market, as on the desktop.
- Ledger shows this week's totals and the newest 50 trades, sets read as sets,
  and says so when there are more.
  Its rows have no action but still take focus, so the cursor shows where the
  player is; corrections stay in the desktop layout.
- View (the two-squares button) opens the focused row's item in the shared
  picture viewer, in Sell now, Watches and Ledger, with its copy buttons; Copy
  name takes the focus so A copies at once. The legend shows the button only
  in those sections; a Ledger trade of several items opens none.
- Exactly one focused control, the controller cursor, whether focus came from
  the pad, a key or the pointer: a 3px outline plus the row cursor's square,
  and never a fill. A fill means chosen (the selected tab, a primary action),
  so where the player is never looks like what is chosen, in either theme.
  The control keeps its own fill under the cursor. The outline is `--fg`
  (`--rail-fg` on the tab rail), drawn inside a row, which sits in a scrolling
  list, and outside a tab or action: at least 6.4:1 in light and 8:1 in dark
  against what it is drawn on. In forced colours the outline and square take
  the system Highlight. The rule lives once, in `app.css`. Tabs sit far enough apart that a cursor beside the selected tab never touches its fill, and a selected tab reserves its bold width so selecting one moves none of the others. Opening a section, by tab, LB/RB or Page Up/Down, moves the cursor into it: its default control, else its first control, else its heading until a control arrives; the cursor never stays on a tab, which the pad cannot reach. A pick that cannot be listed yet stays readable and reachable, its verb dotted; A on it moves the cursor to the notice's action, which names what will happen, and X runs that action directly. Focus moves by
  direction to the nearest control (`spatial.ts`), and within an open dialog
  only. A, B, X and Y always mean select, back, the section's own action and
  scan; a legend along the foot names them for the section on screen.
- Up and down only ever move focus. Left and right step a focused number field,
  so passing through a price on the way to Send cannot change it. The desktop
  dialogs this layout opens draw any focus as an outline, since focus moved by
  the pad is not `:focus-visible`.
- The window takes the whole screen: gamescope letterboxes a smaller one.
- Lists are rows, not tables: name, the decision fact, and one action. Detail
  that needs a table stays in the desktop layout.
- Text entry is avoided. Where it is unavoidable (warframe.market sign-in) the
  shared dialog opens and Steam's on-screen keyboard does the typing.
- The relic overlay is zero-touch here: no placement settings, and nothing in
  this layout has to be pressed during a reward screen.
- A price-watch hit shows as a strip between the title rail and the section
  (`GamingOffer.svelte`), in place of the desktop banner: who and what, the
  whisper in mono, and three actions the pad reaches by moving up - Copy
  whisper, Open on phone and Dismiss. It shares the banner's offer state
  (`watches/offer.svelte.ts`), so the recheck and Copy behave the same.
- Open on phone opens a dialog with a QR code for the item's warframe.market
  page (`ui/QrCode.svelte`), for a player who has no paste button bound or
  whose clipboard does not reach the game. The code is drawn locally as SVG,
  dark modules on `--qr-light` in both themes because scanners read that way
  round, with a four-module quiet zone and at least 4 pixels a module on the
  1280 by 800 screen. The living styleguide carries only the section tabs
  (Controls on rails); `gaming-offer.spec.ts` covers the offer in both themes
  at that size.

### In-game notice

A notification the player chose to see In game appears as one card over the
focused game window: top right, below the mission area, 420 by 88 units on a
1080p window and scaled with it. It uses the reward card's `--reward-*`
palette (`html.game-notice-surface` shares the token block) and its 3px
ink (`--reward-fg`) edge marks that it suggests an action, as the app's action
edge does. Three lines, each one
line and ellipsized because the surface is sized before its text is known: the
category in caption capitals, the evidence, and the next step ("Whisper copied
· press Ctrl+V in chat", or "Switch to TennoWorth to copy the whisper"). Under
gamescope there is no keyboard, so the copied hint reads "Whisper copied ·
paste it in chat with your Ctrl+V button", the binding Gaming Mode's Setup tip
explains. It has
no buttons, never takes focus or clicks, and leaves after 10 seconds or when a
newer notice replaces it; there is no queue, so nothing is shown late. A reward
screen outranks it. The native Wayland renderer draws the same layout in
`wayland.rs`; changing the webview card does not change that one.

When the player switches to the app, the latest price-watch hit waits as a
banner in the shared `general-banner` pattern with the action edge, like the
update banner: who and what at which price, the whisper in mono so it can be
selected, Copy whisper, Watches and Dismiss. It says how long ago the order was
seen, rechecks warframe.market once when the app comes to the front, and says
whether the order is still there, a gone order in dashed amber since the hit
may now be stale; it leaves after 15 minutes. Once the
recheck finds the order gone, Dismiss is the primary action and Copy whisper a
plain one, in Gaming Mode too; on the Watches view the banner drops its
Watches button. The desktop
preview takes `&sample=watch-offer` (and `watch-offer-gone`) to show it.

Keep native window behavior and Windows/Linux constraints explicit. If native
and frontend implementations must share a value or calculation, use the
repository's shared parity-fixture approach rather than copying constants.

### Field shimmer

`{@attach shimmer(…)}` in [shimmer.ts](../frontend/src/ui/shimmer.ts) draws a moving
light, 4px scanlines and lit edge rules in `--ink-bar` over a `.shimmer-field`
wrapper, adapted from the YoRHa terminal input shader. It is an exception to
the rule against glows and decorative gradients, scoped to the fields that start a
task, and it shows their state:

- **Market lookup** (hosted site and desktop): a quiet idle sweep at rest marks
  where to start. While focused and empty it runs in full, with sparks in `--fg`
  in the dark theme only; once a query shows results it returns to the quiet
  sweep so the eye moves to the table.
- **Sell name filter**: the quiet sweep at rest, one light pass when
  <kbd>/</kbd> moves focus there so the jump is visible on a long table, and the
  full sweep while focused. A click gives no pass, and the filter never shows
  sparks.
- **Sell tag list box**: nothing at rest, so it never competes with the name
  filter's idle sweep. Opening the list with `+ N more` moves focus into it
  with one light pass, and it runs the full sweep while focused, without sparks.

The idle sweep runs at about half strength with dimmer edges, so the field
reads as calm beside data. Never let two fields on one screen sweep at rest,
and never add it to secrets, prices, quantities or writing fields. Reduced motion shows only
the lit edges. The canvas ignores the pointer, is hidden from assistive
technology and never replaces the focus outline; the animation stops when the
window is hidden or the field is off screen. Select Field shimmer in the living
styleguide's Data state control.

### Language picker

The desktop's first launch asks which language TennoWorth should speak, once,
in a modal dialog (`LanguagePicker.svelte`) over the app. The cursor starts on
the game's own language, read from the head of EE.log and tagged Your game;
without one it starts on English. Every offered language is a row in a
three-column radio grid (two below 40rem), named in its own script with the
English name under it, and the selected row is the ink inversion with the row
cursor's square. Moving the cursor switches the whole app behind the scrim to
that language, so the choice is seen rather than imagined. Enter or Continue
saves it; Escape does not dismiss it, because the dialog exists to make that
choice. One choice sets the app language and the relic overlay's reward
language (following the game when they agree); both stay separately
changeable in Settings. A failed save says so in place and lets the second
press go on, and the next launch asks again.

It goes further than [Motion](#motion) allows elsewhere, in this one dialog,
which appears once: the title rail draws
across, the body scans in under a 2px line, the title cycles "Language" in
every language until the player acts, changed text decodes character by
character, and Continue collapses the dialog like a CRT switching off before
the page behind decodes once into the chosen language. The decode writes only
text node values and yields to any update the page makes. Reduced motion shows
the same dialog and text with none of it.

The decode is also the one motion of a language switch anywhere, so a switch
reads the same in the picker and in Settings: each change decodes only the
text it rewrote (item names, numbers and native language names stay still),
and a newer switch settles the running decode first (`decodeChange` in
`ui/decode.ts`). Mark a region `data-no-decode` when it animates its own text. Open it in the desktop preview with
`&sample=first-language` (and `&game=pt` for a detected game language).

### Landing strip tagline

The strips' tagline beside the brand (the site's guide pages and desktop first
run; the landing's statement stands in for it) takes only the room the status cells leave and truncates with an
ellipsis, an exception to "truncation needs an accessible full value". It
repeats the page's statement, so nothing is lost. Sized by its full text, it
used to wrap the site links onto a second row as soon as the market age
loaded, dropping the page 40px after every load. Verified on the hosted
pages in both themes from 320 to 1440px.

Checked table rows use a restrained selected fill and a leading ink mark.
Hover has its own selected fill, and keyboard focus adds an inset outline.
These states supplement the checkbox rather than replace it. Selected light
rows retain at least 4.5:1 supporting-text contrast. Input placeholders use the
readable muted token with full opacity.

For any additional exception, document the surface, the rule being varied, why
the shared pattern is unsuitable, and the verification performed. Broad visual
direction changes require explicit approval, not an incidental component edit.

## Living reference and verification

Open `/?styleguide` on the development server for the living reference in
[Styleguide.svelte](../frontend/src/dev/styleguide/Styleguide.svelte). It consumes
production tokens and shared patterns, not copied mock CSS, and is excluded
from production builds. It shows both themes, interaction and failure states,
long content, a table that fits its pane, and an editable native dialog. Theme
choices and sample edits do not persist or invoke account operations. It is an
reference for the approved visual direction, not a separate design system.

For UI changes, use the existing responsive suite in
[frontend/tests](../frontend/tests) and the checks described in
[contributor checks](../CONTRIBUTING.md#frontend-checks). Extend coverage for new behavior rather
than considering existing green tests sufficient.

Review affected screens at narrow, intermediate, and wide widths, including
320 CSS pixels, and short heights such as 480 CSS pixels. Exercise actual styled
routes with realistic data, both themes, keyboard navigation, local table
scrolling, and open dialogs. Check long names and loading/empty/error states.
Use 200% zoom as an additional stress case. Record which runtime and mechanism
were tested; do not generalize browser results to native Windows or Linux.

The styleguide browser tests check overflow, core text-token contrast pairs,
data states, modal editing and focus restoration. Linux Chromium/WebKit visual
baselines cover both themes at narrow and wide widths. Generate candidates with
`bunx playwright test --grep 'reference stays readable' --update-snapshots`,
inspect the images, then rerun without that flag. Use the browser version pinned
in the lockfile and a consistent Linux runtime. Never bulk-accept unexplained
differences to make a gate green.

`design-system.spec.ts` exercises the desktop views in both themes, shared
control targets, column widths, keyboard theme selection and listing review, and
the isolated browser reward surface. `design-system.test.ts` scans all
shell, feature, shared UI, and development component style blocks and
`shell.css` for literal colors and nonzero pixel radii, and those plus
`app.css` for any text size that is not a token (a number, a keyword such as
`smaller`, or a `calc()` in the size slot of `font`) and any padding, margin
or gap, `grid-gap` included, over 2px that is not a token. A `var()` fallback
counts as a literal. A literal kept on purpose is an entry in that test's
exception list, keyed by file, selector and declaration, with its reason, and
an entry that no longer matches fails the test. Inline styles and
arbitrary semantic misuse are not covered by that source check. These checks
run through the existing test/browser CI jobs; no optional manual command is
needed to include them. They are not a complete accessibility audit. Review
visual differences and actual behavior; automation does not replace design review.

`trade-session.spec.ts` adds mode selection, lot-aware review, preserved edits,
changed-order reconfirmation, decreased safe quantities, and unavailable/zero
allowance states. Open its fictional dataset through the living reference's
Open sample app link, which starts on Trade Session.

Playwright's WebKit is a newer build than the system WebKitGTK the Linux app
ships on, so a layout that passes there can still collapse in the app: the
Column guide once rendered as its bare title rail in WebKitGTK 2.52 only. The
desktop probe (`ui-smoke`) therefore records layout evidence for dialogs from
the real webview, and `check-probe-report.ts` gates on it. Add a dialog to that
evidence when it depends on flex or grid sizing that engines resolve differently.

Run the applicable repository gates for each implementation batch. Complete
cross-platform verification in actual desktop windows before claiming Windows
and Linux resize/scaling support. Documentation-only changes require link,
consistency, and whitespace checks, not a new visual certification.

## App icon

The mark is the hex lattice on a transparent ground. Classic blue is its own
colour and the default everywhere: the favicon, the installed icons, the
installer, shortcuts and the Linux launcher. Below 48px a compact drawing
replaces the detailed one, with heavier strokes and a solid centre.

The desktop App icon setting (Appearance, under Colour mode) can
draw the window and tray icons in ink or rag, the light and dark `--fg`
tokens, or match the resolved colour mode. Its options are radio cards in a
two-column grid that stacks below 760px. Each card holds the shared square
radio, a preview of its mark on the light and the dark `--bg`, and a name with
a hint. The selected card is the ink inversion, like other mode cards; its
radio, hint and focus ring take the `--on-ink` pair so the check stays visible,
and the previews keep their own grounds.
On a GTK Wayland session the window and taskbar keep the launcher icon, and the
setting says so; the tray still follows it. `scripts/build-icons.ts` generates
every icon and preview from one drawing and the tokens; change the mark there,
never in an output file. Select App icon in the living styleguide's Data state
control for the production row.

## Community usage chart

The hosted community section uses a daily bar chart with an expandable exact-value
table. Bars share the accent token; incomplete days use muted bars and explicit
coverage text in the table. One-pixel bar gaps keep all 90 days within narrow
panels; endpoint dates orient the chart without crowding it. Zero has no filled bar and remains an explicit table
value. Loading, unavailable, empty, and stale states never invent observations.
Select Community usage in the living reference’s Data state control for the
production chart with fictional daily counts.

## Ledger weekly chart

The Ledger charts plat from sales per local week, Monday to Sunday, for up to
12 weeks. It follows the community chart's construction with three
differences. Bars are `--ink-bar`, because this is the user's own record
rather than a public count. The running week is a dimmed `--muted` bar
labelled "this week so far", so a partial week does not read as a drop. A
dotted `--faint` rule marks the median finished week, as Sparkline's 90-day
median does. Weeks before the first recorded trade are not drawn: the ledger
was not running then, so they are unknown rather than empty. A "Show as table"
disclosure holds the exact values. Beside it, top sellers are ranked bars on
the largest seller's scale, with everything past the eighth folded into an
Other row. The game trades a prime set as its parts, so a side of a trade
holding every part of a set reads as the set: the history names it, with the
parts it covers after it in `--muted` text, and top sellers counts it as one
item. Without the market snapshot, the history shows the parts the log named,
and top sellers counts them as parts too.
Every figure covers the whole record, and the history pages back to the first
trade. When the totals fail while the trades load, the history stays, each
total is a `Missing` dash, and a RetryNotice takes the charts' place.
Each history row ends in a quiet ✎ that opens an edit row under it, on
`--panel-2` in body type. It changes how the trade counts, never what the game
logged: plat per item for a sale of several items (whole plat, with a live
"left to place" line in `--bad` until the shares add up, and Save disabled
until they do), showing sets as their parts, and leaving the trade out of the
totals, charts and top sellers. Escape cancels and returns focus to ✎; Undo
edits goes back to the trade as logged. An edited row says so after its items
in `--muted` caption text ("· edited"), and a trade left out reads "· not
counted" with the whole row in `--muted`. Below 760px the two panels stack. Select `sample=long-history` in
the desktop preview and open Ledger to see the production chart.

## Trade presence

The user's warframe.market status uses the website's own names and choices:
Online, Online in game and Invisible, and "keep status for" While running, 30m,
1h, 2h or 4h. Nothing is offered that the website cannot show, so there is no
activity or mission text. Following the game is the app's addition and is off
until the user turns it on.

Once the session is unlocked, the status strip's WFM cell shows the status word
and a 7px mark in a trigger outlined like Refresh ▾, so it reads as a menu
rather than a label; it opens a menu with the same shape as More ▾. The mark's shape
carries the state as well as its hue: filled `--good` for Online in game, a
`--good` outline for Online, a faint `--muted` outline for Invisible, and filled
ink when the user has something to do. `PresenceMark.svelte` is its only
definition, and the word always sits beside it. An account warframe.market
refuses reads Verify account, with a `--bad` outline.

The cell shows the next step without being opened. Signed out and Locked show
the state and an ink-outlined Sign in → or Unlock → that opens the matching
dialog. Invisible while Warframe is running is the costly case, because most
buyers filter for online sellers: the trigger takes the ink action edge and
a filled Go online sets Online in game in one click. Invisible after the game
closes is what Follow the game is meant to do, so it stays calm with a dotted
Auto tag, which marks any status that following is holding. An unreachable
status channel reads Unknown with "retrying". These share one reserved slot
beside the trigger, as the word does inside it, so a status change never
changes the strip's width or height.

Settings shows the status first on the warframe.market summary card, with the
session on its second line; while signed out or locked the card names the
state and the step instead, and never a status the channel cannot show. The
account words are one set everywhere: Sign in, Sign out, Unlock, Locked,
Signed out. The status menu scrolls inside itself when the window is shorter
than it. The account panel's Trade presence group holds the
status as a `.ui-segmented` choice, Follow the game with the status chosen for
when Warframe closes, and keep status for. Follow the game's description
states warframe.market's rule that Online in game means answering and trading
within 15 minutes, in plain text before it is enabled: a caution, not something
to fix, so it takes no tone. Keep status for is disabled, with its
reason, while following manages the status. A status picked by hand pauses
following until the next game session: a plain notice says so and offers
Follow the game now. A refusal from warframe.market, such as an unverified
account, is a bad-toned notice. Connection detail sits in a closed
troubleshooting disclosure. The tray mirrors the strip in a Status submenu.

Select Trade presence in the living styleguide's Data state control for the
production Settings group. The desktop preview takes
`&presence=website|closed|unverified|unreachable` for the other strip and
Settings states.

## Fallback WFM sign-in

When the in-app sign-in window cannot load warframe.market, the login dialog
asks for the browser's `JWT` cookie and shows `WfmTokenGuide.svelte`: a
`.ui-segmented` browser choice (Firefox, Chrome / Edge) above numbered text
steps, with keys in mono `kbd` caps. Steps name the devtools tab rather than
picture it, because browser devtools are redesigned often and an outdated
drawing misleads. Explanatory sentences stay outside the uppercase field label.
Select WFM token sign-in in the living styleguide's Data state control.

## Installed update notes

“What’s new” uses the native dialog pattern with a 47rem maximum width and a
`--text-dialog-title` heading. Its explanatory header deliberately uses the
normal panel surface instead of the inverted authentication-dialog rail, as in
the approved mock; scoped overrides prevent the authentication form’s negative
header margins from clipping the heading. A single summary combines skipped releases into
New & improved and Fixes; Action needed entries stay fully visible before
ordinary highlights. Long gaps offer Show all changes and a release-by-release
disclosure. Version range, partial history, and an unknown starting version are
explicit. Use green only for a confirmed installed upgrade; reopening notes or
an unknown earlier version uses neutral status text.

Got it, Close and Escape dismiss the same summary. Failed acknowledgement
closes the dialog and leaves a persistent corner notice with Retry saving and
Dismiss notice, rather than hiding the error below a long dashboard. The footer points to Settings
→ Updates → What’s new; short windows scroll the whole dialog so actions remain
reachable. Theme/resizing preserve expanded content. Automatic presentation waits
for the hydrated, visible, focused main window and never stacks over another
modal or pending recovery. Select Update notes in the living styleguide to open
the production dialog with a fictional upgrade state.

## Public selling guides

Public decision pages reuse the hosted shell palette, reading typography,
`.ui-panel`, title rails, `.ui-toolbar`, and `table.tw`, under the landing's
own status strip and footer (`SiteHeader.svelte`, `SiteFooter.svelte`). Their
section headings are rails with the square marker, names use `td.l` and prices
`td.price` with the quiet unit, as on the landing. Prose caps its reading
width; numerical comparisons stay tables that fit their pane through the
shared fit steps (`{@attach fitTable}`), with keyboard skip/scroll controls. Every
ducat comparison, on the site and in the app, is platinum per 100 ducats. A guide
table fits a 320px screen as built, before the fit runs and without
JavaScript, so its headings wrap and a secondary fact that would otherwise
need a column (the ducat cost on the ducats tool) sits under the name in a
muted caption (`td .sub`). No separate marketing palette or decorative
hero is introduced. Shared selling-guide navigation links the homepage, sets,
ducats and equally visible Windows/Linux download information.

The homepage search keeps its query in `?q=`, rewriting the current history
entry as typing settles rather than adding one per keystroke, so Back from an
item page returns to the same results. The canonical address stays `/`. A
missing address is a real HTTP 404 rendered from the same public page: brand
header, guide links, a panel titled Page not found with a plain search form
that submits to `/?q=`, and the footer. It is static and not indexed; the theme
boot script still runs so it follows the visitor's mode.

The initial HTML contains the dated comparison and explanation. Enhancement
refreshes the comparison atomically from same-origin market data; failed or
older refreshes retain the timestamped values. No-JavaScript visitors receive
the same explanation and data with search/sort controls disabled. Public item
pages label missing values and recent observations explicitly; they never
imply that absent dates form a continuous history. The existing theme control
is available after enhancement, and theme boot resolves the initial mode.

Public selling decisions reuse the same analytical table grammar: activity is
reported volume, never a prediction of sale time. The desktop download page
reuses FeatureRail with an explicit illustrative-data label. Its initial HTML
loads the shared component CSS before hydration so the no-JavaScript sample
keeps the same layout. Item history loads on demand, retains exact UTC dates
and source gaps, and uses the existing 100-row Pager. It is offered only for
items the history holds untiered; a page for an item that trades in tiers
(relic refinements, fish sizes, crafted or blueprint, veiled rivens) says so
in a line instead of offering a load that always ends unavailable. The public-guide example
in the living reference includes the production history interaction with
fictional data.

### Public decision summary

The three pilot set item pages (`bo_prime_set`, `braton_prime_set`,
`burston_prime_set`) open with a decision summary immediately below the H1,
before the introductory prose. It answers one question — is the observed set
median above or below the quantity-weighted sum of its component medians? — and
then hands the reader to current orders or the desktop app. It is not a personal
sell list and does not expose inventory, earnings or an intended sale.

- The summary's title is the rule's answer, marked as coming from median
  prices ("By median prices: sell the set", "By median prices: sell the parts
  (close)"), so the advice is the loudest line without reading as a live
  quote: the desktop app applies the same rule to live asks, and the two can
  differ. Without the rule's answer (no reported set volume) the title is the
  gap itself. Below the quantities, a separate paragraph states what
  TennoWorth's set rule says on these medians, with the gap printed once
  there, and names the condition that decided it: the lead against the
  margin the rule asks for, or the set's reported volume against its floor. When the gap is inside the margin either
  way, it says the two sales are close instead of presenting a plat or two as a
  clear call. It is phrased as the rule applied to the page's medians, not as
  what the desktop app would do, because the app applies the rule to live
  asks. Without a reported set volume the paragraph is omitted. The volume floor is a liquidity bar, not a sale-speed claim, and the
  copied decision includes the paragraph.

- The verdict has explicit set-higher, parts-higher, tie and unavailable
  states. Copies are counted across distinct components; the page never turns
  component copies into a claim about listings, buyers or sale speed. The parts
  total is labelled as a quantity-weighted sum, not a bundle median, and the
  48-hour volume is labelled as the set's reported volume only.
- The snapshot timestamp is the only date shown, once, in the summary's head;
  per-item observation dates are explicitly unavailable. The orders link is
  the primary action and Copy decision a quiet one; the two prices sit in one
  `.ui-totals` strip. Missing prices or quantities suppress the verdict and
  keep the known values, orders links and explanation. Ties and parts-positive
  cases use their own wording.
- `Copy decision` copies the same model-derived text shown in the disclosure,
  announces success or failure through a persistent polite live region, and
  falls back to a selectable text block. It is disabled before enhancement.
- Open Graph and Twitter metadata are generated from the build snapshot and
  keep the search title stable. The page may hydrate to a newer snapshot and
  then shows an ageing notice; shared previews can remain older, so the date is
  part of the answer and the page does not promise that previews and the live
  page agree.
- The set-versus-components table gains an orders link after each name only
  on these set pages, so component order links sit beside the quantities they
  refer to, at every width. The
  public-guide reference in the living styleguide shows the summary with
  fictional data.
