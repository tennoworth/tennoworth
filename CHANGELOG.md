# Changelog

Desktop releases. Versions are `desktop-v<version>` tags.

**Pre-1.0 the minor digit is spent sparingly, because 1.0 has to mean
something.** It is not a counter of how much work happened.

- **patch** - the default, and where nearly everything belongs: bug fixes,
  dependency bumps, internal work, and ordinary user-facing features and UI
  work. A new view or a reworked screen is a patch.
- **minor** - reserved for changes to *what the product is or what it is
  compatible with*: a distribution channel added or removed, a persisted
  database / inventory / export format change, an updater or package-identity
  change, a whole-product overhaul, or anything that breaks compatibility.
  If you cannot name the thing that changed shape, it is a patch.
- **major** - 1.0 only, and only when the compatibility contract below is one
  the maintainer is willing to stand behind: database migrations, export
  formats, updater continuity, package identity, supported operating systems.

**Not every change needs a release at all.** The web app is continuously
deployed from `main` and identifies itself by build commit, not by this
version - a change confined to `frontend/` reaches tennoworth.app on
promotion and needs no desktop release. Cut one when desktop users have a
reason to update.

`bun scripts/release.ts prepare <bump>` opens a deliberately incomplete,
structured section here. Before merging the bump, replace every placeholder:
the release body starts with exactly one contextual emoji in
`# <emoji> TennoWorth Desktop X.Y.Z`, follows with an announcement and a
separate plain-language summary, groups top-level bullets below plain-text
category headings under `## Changelog (N)`, and ends with `## Updating`.
`N` must equal the number of top-level bullets. No other emoji belongs in the
entry. Use `🐧` for Linux/Wayland, `🪟` for Windows, `🔒` for security, `🎨`
for appearance, or another single symbol that honestly describes the release.

`bun scripts/release.ts check` enforces this contract as soon as the desktop
version moves ahead of the latest published tag. The release workflow repeats
the same validation through `bun scripts/release.ts notes --release` before
building either platform. Historical entries are intentionally not backfilled.

Releases up to and including 0.3.8 predate this file, and their notes live on
the GitHub releases themselves.

App summaries are generated from annotated bullets in this file. For releases
newer than 0.7.1, include at least one plain-English bullet in this form:
`- **What the person can do** A short explanation. <!-- app-note {"id":"stable-change-id","kind":"improved"} -->`
Kinds are `improved`, `fixed`, and `action`; optional `platforms` restricts a note
to `windows` or `linux`. Stable IDs deduplicate repeated notes. Optional
`supersedes` explicitly replaces earlier non-action IDs; action notices cannot
be hidden this way. Keep titles under 100 and explanations under 600 characters.
The annotation is omitted from published release bodies.

After editing, run `bun scripts/release.ts app-notes`. Release checks and frontend
builds reject a stale bundle. Historical releases through 0.7.1 keep their original
format; the app explicitly identifies incomplete coverage for older upgrades.

## 0.10.121 - 2026-12-30

# 🔖 TennoWorth Desktop 0.10.121

TennoWorth Desktop 0.10.121 is ready.

This release is for everyone who sells with TennoWorth, and most of all for anyone who listed Cinta, Ambassador or Ghoulsaw parts. Those could go up as the wrong version. The app also stops calling prices good before it has checked them. Scan once after updating.

## Changelog (11)

### Selling

- **Weapon parts are listed as the version you hold** Some parts sell both as a blueprint and as the built part, and the app could list the wrong one. It now reads which one you have, shows it after the name and prices it that way. If you hold one of these parts, listing waits until you scan again. <!-- app-note {"id":"part-version-listed","kind":"fixed"} -->
- **Check your old listings of eight parts** If you listed any of these from the app, check on warframe.market that the listing says blueprint or crafted correctly: Cinta Upper Limb, Lower Limb, Grip and String, Ambassador Barrel, Receiver and Stock, and Ghoulsaw Blade. The app does not correct old listings. <!-- app-note {"id":"check-part-listings","kind":"action"} -->
- **Trade Session shows estimates before you sign in** It said 0 listings and nothing to list, beside a Sell view full of items. It now plans a batch from the same estimates as Sell and says that they are estimates. <!-- app-note {"id":"trade-session-estimates","kind":"fixed"} -->
- **Trade Session sells mods that have an Atragraph card** Serration, Vitality, Streamline and others were left out. They are listed as the regular card, and live prices no longer mix the two cards. <!-- app-note {"id":"atragraph-regular-card","kind":"fixed"} -->

### My orders

- **Each listing is compared with its own version** A radiant relic is no longer told to match the intact price, nor a crafted part the price of its blueprint. <!-- app-note {"id":"orders-own-version-price","kind":"fixed"} -->
- **Missing live prices are no longer called no issues** My orders says how many prices warframe.market did not answer for, and which listings they belong to. The check also works with more than 100 listings. <!-- app-note {"id":"orders-missing-prices","kind":"fixed"} -->

### Relics

- **Relics that hardly sell are counted apart** They carry the Slow to sell label, and the Expected total shows them separately as what you get if they sell. The reasons also stay readable in a small window. <!-- app-note {"id":"slow-relics-apart","kind":"improved"} -->

### Gaming Mode

- **See how old your scan is** Gaming Mode shows the scan's age, warns about old prices and says when a scan failed. All priced well appears only after a live check, and Sell names the rank or version of each item. <!-- app-note {"id":"gaming-mode-scan-age","kind":"improved"} -->
- **Late screenshots are deleted on Steam Deck** A screenshot for the relic overlay that arrived too late could stay in the temporary folder until the next one. It is now removed. <!-- app-note {"id":"gaming-mode-late-screenshot","kind":"fixed","platforms":["linux"]} -->

### Linux

- **Updated Linux system libraries** Another program on your PC could cut TennoWorth off from system messages or make it use a lot of memory. The new versions fix that. <!-- app-note {"id":"zbus-5-19-2","kind":"fixed","platforms":["linux"]} -->

### Feedback

- **See how your report is handled** A link beside Send opens a page on who can read a private report, how long it is kept, and the outside AI service that may summarize it. <!-- app-note {"id":"report-handling-link","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.120 - 2026-12-29

# ❄️ TennoWorth Desktop 0.10.120

TennoWorth Desktop 0.10.120 is ready.

This release is for everyone, and most of all for anyone on Windows or using the app in another language. Text is sharper, every language is drawn in one font, and controls answer when you use them. It also brings some snow and a countdown for the New Year.

## Changelog (8)

### Reading

- **Sharper text on Windows** The page background kept most text from getting Windows' sharp edges. Tables, the sidebar and headings now have them, at 100%, 125% and 150% display scale. <!-- app-note {"id":"sharp-text-windows","kind":"improved","platforms":["windows"]} -->
- **One font in every language** Russian, Ukrainian, Polish and Turkish were partly drawn in a different font, and some Russian headings overlapped. Japanese, Korean and Chinese now each use a font made for them. <!-- app-note {"id":"one-font-every-language","kind":"fixed"} -->

### Controls

- **Calendar filters show what is on** A filter fills when it is on and fades when it is off, and the events move to their new place. Double-clicking one no longer selects its text. <!-- app-note {"id":"calendar-filters-answer","kind":"improved"} -->
- **Sections open and close smoothly** Fold-outs, Settings sections and Top picks unroll instead of jumping, and tick boxes draw their tick. Your system's reduced motion setting turns this off. <!-- app-note {"id":"sections-unroll","kind":"improved"} -->
- **Every button answers the pointer** Some buttons, links and column headings did nothing when you pointed at them. They all respond now. <!-- app-note {"id":"controls-answer-pointer","kind":"fixed"} -->

### New Year

- **Lights and snow until 6 January** They stop moving when you click away from TennoWorth. Turn them off under Seasonal look in Settings, Appearance. Gaming Mode has none. <!-- app-note {"id":"seasonal-look","kind":"improved"} -->
- **A countdown on New Year's Eve** If TennoWorth is open at midnight on 31 December, it counts down the last ten seconds and lights some fireworks. It waits if you are in a trade session or reviewing a listing. <!-- app-note {"id":"new-year-countdown","kind":"improved"} -->

### Supporting TennoWorth

- **A page that says what support pays for** The support link opens a page on tennoworth.app. The app now asks at most once a year, and nothing is locked behind it. <!-- app-note {"id":"support-page","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.119 - 2026-12-27

# 💬 TennoWorth Desktop 0.10.119

TennoWorth Desktop 0.10.119 is ready.

This release is for everyone who sells with TennoWorth. You can now send feedback privately from the app, choose in one place what you share, and keep copies of your ranked mods and arcanes. It also ranks newly released items fairly and adds some quiet motion.

## Changelog (10)

### Feedback and sharing

- **Send feedback without a GitHub account** Send takes your report privately to TennoWorth's maintainer. You see everything in it first, and you can add your Discord name if you want a reply. Post on GitHub is still there. <!-- app-note {"id":"private-feedback","kind":"improved"} -->
- **Choose once what you share** One scale in Settings replaces the separate switches: nothing, a daily count, prices, or codes for what broke. Nothing is shared until you choose, and what you share today stays as it is. <!-- app-note {"id":"one-sharing-scale","kind":"improved"} -->
- **Turning price sharing off stops all of it** Turning it off and on again could still send a sale read just before, and a riven rating already being sent was not stopped. Both are fixed. <!-- app-note {"id":"sharing-off-is-off","kind":"fixed"} -->

### Selling

- **Keep ranked mods and arcanes too** A new choice in the keep rules holds back as many ranked copies as unranked ones, those in use first, then the highest ranks. It is off until you turn it on. <!-- app-note {"id":"keep-ranked-copies","kind":"improved"} -->
- **A crowded price says so where you set it** When 20 or more sellers ask within 10% of each other, the listing review tells you to match the lowest ask to sell first. The crowded tag and filter in Sell are gone. <!-- app-note {"id":"crowded-at-the-price","kind":"improved"} -->
- **New items are no longer ranked down** Items released during the year of DE's usage figures lost Priority for the months they were not out. They now rank like any other item. <!-- app-note {"id":"new-items-fair-rank","kind":"fixed"} -->

### Baro

- **Baro's relics are recognised** The relic he brings shows its real name and price, and the Calendar can tell whether you hold it. <!-- app-note {"id":"baro-relics-known","kind":"fixed"} -->

### Look and feel

- **Quiet motion where something changed** A scan marks the figures it changed, a new listing gets a stamp, and rows glide when you sort. Your system's reduced motion setting turns it off, and Gaming Mode stays still. <!-- app-note {"id":"motion-marks-change","kind":"improved"} -->
- **My orders no longer says none while it loads** It shows a dash until warframe.market answers, instead of looking like you have no listings. <!-- app-note {"id":"orders-unknown-not-none","kind":"fixed"} -->
- **Links and folders open reliably on Linux** On some desktops, Post on GitHub froze until the browser closed and showing saved files failed to open the file manager. Both work now. <!-- app-note {"id":"linux-links-open","kind":"fixed","platforms":["linux"]} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. If the app does not open, download it from the assets below and install it over the version you have. Downloads for Windows and Linux, including Steam Deck, are there.

## 0.10.118 - 2026-12-27

# 🧭 TennoWorth Desktop 0.10.118

TennoWorth Desktop 0.10.118 is ready.

This release is for everyone, and first for anyone whose app stopped opening: TennoWorth did not start again after it was closed on Meta Drift. If that is you, download this version below and install it over the old one; your data stays. It also gives every item one value on every page, puts all your keep rules in one place, and fixes dozens of smaller things found by walking through the whole app.

## Changelog (17)

### Starting and updating

- **The app opens again after Meta Drift** TennoWorth could not start when Meta Drift was the last page you had open. It now starts on any page. <!-- app-note {"id":"start-after-meta-drift","kind":"fixed"} -->
- **A broken page cannot lock you out** If a page ever stops the app from starting, the next start opens Sell and tells you why. The error screen can install a known update and always shows the download address. <!-- app-note {"id":"skip-page-that-breaks-start","kind":"improved"} -->
- **A stuck update can be tried again** An update download that receives nothing for a minute stops and says so, instead of showing Installing until you quit. <!-- app-note {"id":"stalled-update-retry","kind":"fixed"} -->

### Prices

- **One value for each item, everywhere** Sell, Set picks, Baro, Trade Session and Gaming Mode now value an item at its likely sale price, not at the lowest ask, so one odd listing no longer changes what your items seem worth. Some totals will look different. <!-- app-note {"id":"one-likely-sale-price","kind":"improved"} -->
- **An emptied price rule no longer becomes 0p** Clearing the price rule box in Settings used to save 0p without a word. The app now keeps your number and tells you what it accepts. If you ever cleared that box, check it once. <!-- app-note {"id":"price-rule-empty-field","kind":"fixed"} -->
- **The 5p minimum is ours** My orders called 5p the minimum of warframe.market. It is the lowest price this app lists at, and it now says so. <!-- app-note {"id":"app-price-minimum","kind":"fixed"} -->

### Selling

- **One Advice filter in Sell** Show only what says Sell now, Wait, falling or reprint, with a count for each. It replaces the Near high and Dip buttons. <!-- app-note {"id":"one-advice-filter","kind":"improved"} -->
- **Slow to sell means one thing** Items with fewer than 5 sales in 48 hours are marked slow to sell on every page. This replaces two labels with different limits. <!-- app-note {"id":"one-slow-to-sell-label","kind":"improved"} -->
- **Hidden listings are named where you sell** Sell and Gaming Mode say when listings are hidden from buyers, with Make visible and Keep hidden beside them. <!-- app-note {"id":"hidden-listings-in-sell","kind":"improved"} -->
- **List what a set, relic or Baro page recommends** The recommended sale can be listed from the page that recommends it. Relics can also be sorted by total value. <!-- app-note {"id":"list-from-recommendation","kind":"improved"} -->
- **Check offer shows the evidence** For a riven offer, it says how similar listings are priced and no longer calls an offer fair, since asking prices cannot prove that. <!-- app-note {"id":"riven-offer-evidence","kind":"improved"} -->

### Keeping items

- **All keep rules in one place** Copies of every item, single items and set parts are set in one editor. An item you pick stays protected even if you later lower Copies of every item. <!-- app-note {"id":"one-keep-editor","kind":"improved"} -->
- **Scrolling no longer changes your numbers** Turning the mouse wheel over a price, a quantity or a setting leaves the number alone. <!-- app-note {"id":"wheel-keeps-numbers","kind":"fixed"} -->

### Calendar

- **What is coming, in one place** Coming dates are listed only in the Calendar, and Baro and Routines link to it with a count of the dates that affect items you hold. When some of what is on sale could not be identified, it says so. Meta Drift is now under Library. <!-- app-note {"id":"calendar-is-the-one-list","kind":"improved"} -->

### Ledger and layout

- **Totals count every trade** The Ledger's all-time totals cover all your stored trades, not only the newest ones shown. <!-- app-note {"id":"ledger-all-trades","kind":"fixed"} -->
- **Easier to read in small windows** Table lines no longer vanish at some window sizes, the page you are on stays in view in the sidebar, and the first pick shows in the smallest window. <!-- app-note {"id":"small-window-readability","kind":"fixed"} -->

### Feedback

- **Reports keep everything you added** Sending a report keeps your note, the figures and your marks, also when you add to an open report. <!-- app-note {"id":"reports-keep-details","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. If the app does not open, download it from the assets below and install it over the version you have. Downloads for Windows and Linux, including Steam Deck, are there.

## 0.10.117 - 2026-12-22

# 🔒 TennoWorth Desktop 0.10.117

TennoWorth Desktop 0.10.117 is ready.

This is a maintenance release for everyone on Windows and Linux.

## Changelog (1)

### Maintenance

- **Fixes and security improvements** The parts TennoWorth is built on are up to date, with small fixes. <!-- app-note {"id":"fixes-and-security-2026-12","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.116 - 2026-12-21

# 📣 TennoWorth Desktop 0.10.116

TennoWorth Desktop 0.10.116 is ready.

This release is for everyone who prices from the app or has seen a price that looks wrong. About 960 items that trade every few weeks now have a price, a real crash or spike shows up instead of the old median, and a price that is the 90-day median says so. Send feedback now freezes the window, lets you point at the exact cell, row or panel, and turns it into a GitHub issue with what the app knew about it. Other players' names are blacked out before anything leaves your computer, and you see the exact picture first.

## Changelog (8)

### Prices

- **Items that trade monthly get a price** About 960 items with trades in the past four weeks but none in the last 48 hours, hundreds of relics and mods among them, now have a price instead of none. Their Avg is the 90-day median, and the calendar gives them no Sell now or Wait. <!-- app-note {"id":"monthly-traded-priced","kind":"improved"} -->
- **A median says it is one** An Avg that is the 90-day median carries an asterisk with a note under the table, and the listing review, Trade Session and the column guides say which figure a price is judged against. The price rule's basis now reads "48-hour average sale, else 90-day median". <!-- app-note {"id":"median-avg-marked","kind":"improved"} -->
- **Real crashes and spikes show up** When an item's price really moves, with many trades and the live order book agreeing, the 48-hour average follows it instead of holding the old median. Caustic Scope traded near 10p and was shown at 60p before. <!-- app-note {"id":"avg-follows-real-moves","kind":"fixed"} -->

### Item pictures

- **Pictures for more items** Every catalogue item can get a picture now, including new primes, mods and arcanes and names with & or '. Quick Thinking, Maglev and Charged Shell no longer show their Flawed card. <!-- app-note {"id":"item-art-every-catalogue-item","kind":"fixed"} -->

### Feedback

- **Point at what looks wrong** Send feedback, in the sidebar and the More menu, freezes the window as a picture. Click a cell, a row or a panel to mark it, then review the picture, what the app knew and your note before anything is posted. <!-- app-note {"id":"point-and-report","kind":"improved"} -->
- **Report a price from its row** Right-click any market row and choose This price looks wrong. The report names the item and carries the prices the row showed. <!-- app-note {"id":"report-price-from-row","kind":"improved"} -->
- **See if it is already reported** Before you post, the review lists open reports about the same item, so you can add to one instead of opening another. <!-- app-note {"id":"already-reported","kind":"improved"} -->
- **Post on GitHub, or keep it** Post on GitHub opens a prefilled issue and copies the picture for you to paste. Save the report keeps the picture and text under Documents/TennoWorth/reports, to share on Discord or anywhere else. Other players' names are blacked out in both. <!-- app-note {"id":"post-or-save-report","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.115 - 2026-12-18

# 🧭 TennoWorth Desktop 0.10.115

TennoWorth Desktop 0.10.115 is ready.

This release is for everyone who decides what to sell from the app. Every screen now gives the same answer: each Sell row says Sell now or Wait with its reason, Sell, Set picks and Trade Session agree on whether to sell a set or its parts, and a price the app is unsure of is marked as such instead of shown as a confident number. Colours now mean one thing each, controls stay readable in every theme and state, and keyboard, sign-in and loading screens always offer a way forward.

## Changelog (13)

### Selling

- **One answer per Sell row** The Advice column now says Sell now or Wait, with a short reason. The calendar decides when it has an opinion; otherwise the price's position in its 90-day range does. The Hold / Sell preset is now Sell / Wait and opens sorted by advice, and List on WFM starts with every Wait row unticked. <!-- app-note {"id":"sell-one-answer","kind":"improved"} -->
- **Sets get one answer everywhere** Sell, Set picks and Trade Session now use the same rule to decide between selling a set and selling its parts, so they no longer contradict each other. <!-- app-note {"id":"sets-one-answer","kind":"fixed"} -->
- **Missing prices show as missing** An item with no live ask or an unknown count shows a dash with its reason instead of 0, and it sorts last. <!-- app-note {"id":"missing-not-zero","kind":"fixed"} -->
- **A Trend column in Top picks** Each pick shows its recent price trend, so you can see at a glance whether to sell now or wait. <!-- app-note {"id":"top-picks-trend","kind":"improved"} -->
- **Trade Session prices you can check** Batches list at the market price. When that price is far from the 48-hour average, the row says by how much and why. A relisted order now shows its change per unit. <!-- app-note {"id":"session-price-caution","kind":"improved"} -->
- **Interrupted batches stay in view** An unfinished batch now also shows on Trade Session and names its items, a new batch leaves those items out, and Discard asks first. <!-- app-note {"id":"interrupted-batch-in-session","kind":"fixed"} -->
- **No reprice from old prices** My orders no longer offers a one-click reprice from snapshot prices alone. It asks you to check live prices first. <!-- app-note {"id":"reprice-after-live-check","kind":"fixed"} -->
- **Relic, ducat and build prices agree with Sell** A rarely traded item with no market median yet is no longer priced at its one high ask in the relic planner, the ducat plan, Baro's ducat suggestions or Build vs buy. Like the Sell list, they now cap it near its few recent trades. <!-- app-note {"id":"thin-market-planner-prices","kind":"fixed"} -->

### Appearance

- **Colours mean one thing each** Green means worth acting on, a dashed amber edge means don't fully trust this, and red means something broke. Price direction is shown with ▲ and ▼. <!-- app-note {"id":"one-meaning-per-colour","kind":"improved"} -->
- **Readable controls on dark bars** Gaming Mode's tabs and the buttons on dark title bars stay readable when hovered or focused. The selected tab is filled, and the controller cursor is an outline with a square. <!-- app-note {"id":"readable-dark-bars","kind":"fixed"} -->

### Account

- **A way forward when signed out or locked** Settings offers Sign in and Unlock. A saved sign-in that can't be opened asks once instead of on every visit, and Gaming Mode's Orders opens it quietly. Sign out starts on Cancel. <!-- app-note {"id":"account-way-forward","kind":"fixed"} -->

### Accessibility

- **Keyboard focus stays where you are** Closing a notice, dialog or menu returns focus to a sensible place, Escape and Enter behave the same everywhere, and an error notice stays until you dismiss it or the action succeeds. <!-- app-note {"id":"keyboard-focus-kept","kind":"improved"} -->

### Reliability

- **Loading is not empty** Views say they are loading instead of saying you have nothing, and every load or save error has Try again. <!-- app-note {"id":"loading-not-empty","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.114 - 2026-12-15

# 🎨 TennoWorth Desktop 0.10.114

TennoWorth Desktop 0.10.114 is ready.

This release smooths two everyday controls for players who list from the app: the Sell filters are easier to open and dismiss, and the Keep editor's controls line up cleanly.

## Changelog (2)

### Selling

- **A clearer Sell filters popover** The Filters popover now has a heading and an outlined Close filters button, with the fields lined up in one row. Escape closes it and returns focus to the Filters button. <!-- app-note {"id":"sell-filters-popover-refined","kind":"improved"} -->
- **A tidier Keep editor** Set quantity is the same height as the fields beside it, and Cancel and Save keep rules sit together at the bottom right of the dialog. <!-- app-note {"id":"keep-editor-level-controls","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.113 - 2026-12-12

# 🩹 TennoWorth Desktop 0.10.113

TennoWorth Desktop 0.10.113 is ready.

This hotfix is for everyone who scans their inventory with the app. Warframe's December 11 update stopped keeping your session where the scanner looked for it, so scans failed after it; they work again.

## Changelog (1)

### Scanning

- **Inventory scans work again** Warframe's December 11 update (Hotfix 45.0.2) stopped keeping your session where the scanner looked for it, so scans failed. The scan now also finds it in the game's login data. <!-- app-note {"id":"scan-session-from-login-data","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.112 - 2026-12-12

# 🎯 TennoWorth Desktop 0.10.112

TennoWorth Desktop 0.10.112 is ready.

This release is for everyone who lists and trades from the app. Every place that judges your listings now gives the same answer, so My orders, Keep, the in-game trade check and Trade Session no longer contradict each other, and the app only offers a one-click fix when it is sure. Automatic scans now wait for the game to load your inventory, so they stop failing at login, and new items like the Update 45 primes get fair prices from their first week.

## Changelog (15)

### Selling

- **The tray matches Top picks** The tray and the evening digest now list the same picks as Top picks, leaving out items the calendar says to hold, and count only copies that are not already listed or kept. A complete set the calendar says to hold no longer heads Top picks. <!-- app-note {"id":"tray-follows-top-picks","kind":"improved"} -->
- **Gaming Mode's Sell says when it cannot be trusted** When hold/sell advice, a calculation or the market data fails, Gaming Mode's Sell shows the problem with Retry, instead of showing held items as picks or working forever. If your crafting goal stops matching the market data, Sell keeps its guidance and only listing waits, and Review the goal opens the Keep editor from any view, including on Steam Deck. <!-- app-note {"id":"gaming-sell-trust-notices","kind":"fixed"} -->
- **Keep a fish, and see listings that sell kept copies** The Keep editor can keep a fish across its sizes, and My orders tells you when a listing sells copies you chose to keep. One fish size no longer stops a whole List on WFM batch, and lowering a listing's quantity works with keep rules on. <!-- app-note {"id":"keep-fish-and-kept-listings","kind":"fixed"} -->
- **A tidier type filter** Sell's type filter is in alphabetical order in your language, offers one Misc option, and names every item type instead of showing some raw. <!-- app-note {"id":"sell-type-filter-names","kind":"improved"} -->

### Listings

- **One answer for every listing** My orders, Gaming Orders, Keep, the in-game trade check, the listing review and Trade Session now judge each listing the same way: whether you can fill it, and how sure the app is. A one-click fix is offered only when the app is sure, and it checks your orders again before changing anything. <!-- app-note {"id":"per-order-verdicts","kind":"improved"} -->
- **No delete offers for items you still own** My orders no longer offers to delete a listing because an old or failed scan missed the item. Items the scan cannot see, such as Ayatan sculptures, imprints and keys, never get a delete offer. <!-- app-note {"id":"no-delete-without-scan-evidence","kind":"fixed"} -->
- **No prices under 5p** My orders no longer calls a 5p listing overpriced or suggests a price below the warframe.market minimum, so Reprice and Fix all prices no longer fail. The gamepad view now quotes the same price the review lists at. <!-- app-note {"id":"five-platinum-minimum","kind":"fixed"} -->
- **Listing more keeps what is already listed** Listing an item, a set or a Trade Session row you already have on warframe.market now raises that listing to the right total instead of shrinking it, and the review shows how many are already listed. Trade Session plans whole listings, so the batch it plans is the batch the review opens. <!-- app-note {"id":"listing-keeps-listed-copies","kind":"fixed"} -->
- **A stricter listing review** Every send is checked against your last scan, keep rules or not, so a batch cannot list a rank you do not hold or more copies than you have. A row lists at the rank the scan found, and the price Use live sets is no longer flagged by the review or by My orders. <!-- app-note {"id":"listing-review-checks","kind":"fixed"} -->

### Trading

- **The trade check runs when a trade starts** The before-you-trade check now runs when the trade window or the dojo trading post opens, not when you look at a whisper tab. Leveled weapons and rank 0 mods no longer give wrong counts, and after switching warframe.market accounts it no longer reads the previous account's listings. <!-- app-note {"id":"trade-check-on-trade-start","kind":"fixed"} -->
- **Sales settle the right listing** A sale made while a scan runs or another listing change is under way still updates its listing. A trading visit is followed until the buyer leaves, with one scan after it, and trades made before the app started are added to the Ledger. <!-- app-note {"id":"sales-settle-reliably","kind":"fixed"} -->

### Scanning and prices

- **Scans timed to the game's inventory load** With automatic scanning on, scans wait for the game to load your inventory, as it does when you return to your ship, so they no longer fail at login. A missed scan no longer stops My orders and Keep from judging your listings, and Settings shows a permission problem within about a minute. <!-- app-note {"id":"scans-follow-inventory-load","kind":"fixed"} -->
- **Fair prices for new items** New items are priced again every market update in their first week, and one odd early trade can no longer make a new item a top pick at many times its price. New primes get launch-week advice from day one, and the Prime Legends returned in Update 45 count as unvaulted. <!-- app-note {"id":"new-item-prices","kind":"fixed"} -->

### Reliability and security

- **Staying signed in** On Windows the app stores your sign-in through an updated credential library, and your saved sign-in carries over. On Linux a late keyring answer can no longer sign you out after you sign in again, and your online status recovers after sleep or a network change. <!-- app-note {"id":"sign-in-keyring-update","kind":"improved"} -->
- **Rivens in backups, and verifiable downloads** Encrypted backups now include your rivens. Each release's checksum file is signed with the key printed in SECURITY.md, and the app ships its third-party licence notices. <!-- app-note {"id":"rivens-backup-signed-checksums","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.111 - 2026-12-05

# 🏷️ TennoWorth Desktop 0.10.111

TennoWorth Desktop 0.10.111 is ready.

This release is for everyone who sells ranked mods and arcanes. Max-rank copies now get their own Sell rows at their own price, a sale updates the right listing, and the app follows the game as you play: it rescans soon after a trade or a fusion, and checks your listings when a buyer whispers you. When something goes wrong, the app now keeps a private record of it on your computer, so a bug report can say what failed.

## Changelog (11)

### Selling

- **Sell max-rank mods and arcanes** A rank 5 Arcane Energize or a rank 10 Primed Flow now gets its own Sell row, priced from that rank's market and listed at it. Copies equipped on any loadout are never offered, and Sell says where they are in use. <!-- app-note {"id":"ranked-copies-in-sell","kind":"improved"} -->
- **Fish sizes priced apart** Each fish size is priced from its own market and listed as its own listing, instead of borrowing the busiest size's price. <!-- app-note {"id":"fish-sizes-priced-apart","kind":"improved"} -->
- **My orders no longer flags ranked listings** A listing for a ranked mod or arcane, a fish size or a veiled riven was wrongly called "not in your inventory". Listings now show their rank or size next to the name. <!-- app-note {"id":"ranked-listings-not-flagged","kind":"fixed"} -->

### Trading

- **Selling a ranked item updates its listing** After you sell an arcane or a ranked mod, its listing is reduced or removed at the right rank. When you own it at several ranks, the next scan shows which rank sold and the listing is updated then. <!-- app-note {"id":"ranked-sale-adjusts-listing","kind":"fixed"} -->
- **The app follows the game as you play** With automatic scanning on, the app rescans soon after the game loads your inventory, after a trade and after ranking up a mod or arcane, and never while a trade window is open. Your chat is never read. <!-- app-note {"id":"game-log-reactions","kind":"improved"} -->
- **A check before you trade** When someone whispers you or joins your squad, the app checks your sell listings against your last scan and your trades left today, and tells you if something needs attention. Trade notifications can also show over the game: turn it on in notification settings. <!-- app-note {"id":"before-you-trade-check","kind":"improved"} -->
- **Games in other languages** Trades are read from English game text. With the game set to another language, the app now says it cannot record trades, instead of staying silent. <!-- app-note {"id":"trade-recording-language","kind":"fixed"} -->
- **Switching accounts** Logging in to another Warframe account now drops the previous account's trades left at once, and asks for a scan when automatic scanning is off. <!-- app-note {"id":"account-switch-allowance","kind":"fixed"} -->

### Reliability

- **A failed update check says so** Offline or with a blocked connection, Settings said "You're up to date". It now says the check failed and lets you retry, and an update found earlier is kept. <!-- app-note {"id":"update-check-failure-shown","kind":"fixed"} -->
- **A private history of problems** The app keeps a short record of what failed, including crashes and runs that did not close normally, on your computer only. Nothing is sent. You can include it in a bug report, or clear it or turn it off in Settings → Privacy & sharing. <!-- app-note {"id":"local-problem-history","kind":"improved"} -->
- **Closing cleanly on Linux** Logging out or stopping the app from a terminal now closes it the normal way, instead of cutting it off mid-task. <!-- app-note {"id":"linux-clean-exit","kind":"improved","platforms":["linux"]} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.110 - 2026-11-30

# 🖼️ TennoWorth Desktop 0.10.110

TennoWorth Desktop 0.10.110 is ready.

This release is for everyone who lists and trades from the app. Clicking an item's picture now opens it large with its name, description and stats ready to copy into trade chat, and selling a prime set as its parts now closes and credits the set's listing.

## Changelog (3)

### Items

- **Open an item's picture large** In the Visual display, click a picture in Sell, Set picks, Relics or My orders to see it full size with the item's name, description and, for mods and arcanes, its stats at every rank and their cost. Copy the name, the description or both as one line for trade chat. The name beside the picture still opens warframe.market. <!-- app-note {"id":"item-picture-viewer","kind":"improved"} -->
- **Pictures and text for nearly every item** Sets, their parts, mods, fish, gems and Vanguard relics now find their pictures, and relics list their rewards, so almost every tradeable item has a picture and a description. <!-- app-note {"id":"item-art-coverage","kind":"improved"} -->

### Trading

- **Selling a set closes its listing** The game trades a prime set as its parts. When the parts you sold make a complete set, your set listing is reduced or removed, the sale counts for it in listing outcomes, and the notification names the set. <!-- app-note {"id":"set-sale-closes-set-listing","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.109 - 2026-11-30

# 🔒 TennoWorth Desktop 0.10.109

TennoWorth Desktop 0.10.109 is ready.

This release is for everyone and changes little you will see. It brings the app's foundations up to date, so its connections, encryption and game detection run on current, maintained libraries, and it checks its connections to warframe.market and TennoWorth against your computer's own trusted certificates. It also stops the title bar clipping your account controls at one window width.

## Changelog (3)

### Security

- **Connections trust your system's certificates** Market data and warframe.market sign-in and listings now verify certificates against the certificate store Windows or Linux already keeps, so a network that relies on its own trusted certificate works as it does in your browser. <!-- app-note {"id":"system-certificates","kind":"improved"} -->
- **Up-to-date foundations** The window toolkit and the libraries behind connections, encryption, storage and game detection are updated to their current versions. Your saved sign-in and settings carry over unchanged. <!-- app-note {"id":"foundations-2026-11","kind":"improved"} -->

### Window

- **Account controls no longer clipped** In a window about 900 pixels wide, with market data a few hours old, the title bar cut a sliver off the account corner. It now wraps onto a second line instead. <!-- app-note {"id":"strip-account-clip","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.108 - 2026-11-29

# 🧩 TennoWorth Desktop 0.10.108

TennoWorth Desktop 0.10.108 is ready.

This release is for anyone who sells prime sets or rivens. Sell now shows a complete set beside its parts and says which sells better, the Ledger counts a set sale as the set, and the Rivens screen tells you whether a roll is one buyers want. Thanks to aeryl1999, who asked for prime sets in Sell and the Ledger, to Lawr on the TennoWorth Discord, who suggested judging riven rolls, and to 44bananas, whose roll sheet the verdicts start from. The window also has its own title bar, fills the screen when maximized, and can install updates by itself if you ask it to.

## Changelog (9)

### Selling

- **Complete prime sets in Sell now** When you hold every part of a prime set, the set gets its own row next to what its parts fetch, and the app says whether to sell it whole or in parts. A winning set is listed as one item. Suggested by aeryl1999 (#556). <!-- app-note {"id":"sell-prime-sets","kind":"improved"} -->
- **Riven roll verdicts** Each riven you own is marked Sellable, Almost or Weak, with the reason: a missing stat buyers want, or a negative that hurts on that weapon. The roll guide starts from 44bananas' "good rolls for selling" sheet, and players can suggest corrections. Suggested by Lawr on the TennoWorth Discord. <!-- app-note {"id":"riven-roll-guide","kind":"improved"} -->

### Ledger

- **Set sales count as sets** A prime set traded as its parts is shown and counted as the set, so a 90p set sale is no longer three 30p parts in Top sellers. Earlier trades regroup too. Suggested by aeryl1999 (#556). <!-- app-note {"id":"ledger-prime-sets","kind":"improved"} -->
- **Correct how a trade counts** From the pencil on a trade, split the plat between its items, show a set as its parts, or leave a wrongly logged trade out of your totals. The trade the game logged is never changed, and Undo edits restores it. Suggested by aeryl1999 (#556). <!-- app-note {"id":"ledger-trade-edits","kind":"improved"} -->

### Window

- **Its own title bar** The status strip is now the window's title bar, with Minimize, Maximize and Close in the corner, so the app looks the same on Windows and every Linux desktop. Drag the strip to move the window; on Linux, drag the outlined edge to resize it. <!-- app-note {"id":"own-window-chrome","kind":"improved"} -->
- **Fills the screen when maximized** On wide screens the app now stretches edge to edge instead of staying a centred column, with the scrollbar at the window's edge. <!-- app-note {"id":"desktop-full-width","kind":"fixed"} -->

### Updates

- **Automatic updates, if you want them** A new setting in Settings → Updates, off by default, installs an offered update by itself. It waits while a listing review or Trade Session is open. <!-- app-note {"id":"auto-update-setting","kind":"improved"} -->
- **Update notes and progress on Windows** The "What's new" notes open again after an update on Windows, and a download shows its progress. <!-- app-note {"id":"update-notes-windows","kind":"fixed","platforms":["windows"]} -->

### Relic overlay

- **No scan of the wrong screen** When the game logs the reward screen late, as it can under Proton, the automatic scan no longer reads the mission results instead. Press your shortcut while the rewards are shown to scan them. <!-- app-note {"id":"late-reward-log","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.107 - 2026-11-23

# 🎲 TennoWorth Desktop 0.10.107

TennoWorth Desktop 0.10.107 is ready.

This release is for anyone who trades rivens. The Rivens screen tells you again whether an offer is fair. Sell now and the market views now share the app's own calculation engine, and the release includes security fixes.

## Changelog (3)

### Rivens

- **Checking an offer works again** Typing a price into "check an offer" on the Rivens screen showed no verdict. It now tells you again how the offer compares with the market. <!-- app-note {"id":"riven-offer-verdict","kind":"fixed"} -->

### Selling

- **One calculation engine for every view** Sell now's rankings and the other market views are now calculated by the same built-in engine the rest of the app uses, so they all follow one set of rules. <!-- app-note {"id":"native-view-rules","kind":"improved"} -->

### Security fixes

- **Updated dependencies** A library the app relies on is updated to fix a published vulnerability (RUSTSEC-2026-0594). <!-- app-note {"id":"security-fixes-0107","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.106 - 2026-11-22

# 🎮 TennoWorth Desktop 0.10.106

TennoWorth Desktop 0.10.106 is ready.

This release is for anyone playing on a Steam Deck or Linux. Started from Steam's Gaming Mode, TennoWorth now opens a controller layout made for the Deck, and the warframe.market sign-in works there and on other Linux systems where it used to crash. Signing in no longer asks for a passphrase on any system, and the Calendar now shows the game's alerts, boosters and Nightwave season.

## Changelog (4)

### Steam Deck

- **A controller layout for Gaming Mode** Started from Steam's Gaming Mode, TennoWorth opens a layout sized for the Deck's screen: Sell now, Rewards, Orders and Setup, with LB and RB to move between them and A, B, X and Y to select, go back, act and scan. A relic reward scan waits for Warframe to be back in front before it reads the screen. The full layout stays one choice away in Setup. <!-- app-note {"id":"gaming-mode-layout","kind":"improved"} -->

### Selling

- **No more sign-in passphrase** Signing in to warframe.market no longer asks you to choose a passphrase, and later launches never ask for one. The saved sign-in is encrypted with a key kept in your system keyring, or in a file only your user can read where there is no keyring, as in Steam Deck Gaming Mode. If you signed in with "Remember on this device", you stay signed in; otherwise sign in once more. <!-- app-note {"id":"no-signin-passphrase","kind":"improved"} -->
- **The sign-in window works on more Linux systems** On systems without GStreamer's audio plugins, including SteamOS, the warframe.market sign-in page crashed a few seconds after opening and the app fell back to asking for a pasted session token. The AppImage now carries those plugins. In Steam Deck Gaming Mode the sign-in also fills the screen. <!-- app-note {"id":"signin-window-audio-crash","kind":"fixed"} -->

### Calendar

- **Alerts, boosters and Nightwave on the Calendar** The Calendar now shows the game's alerts with their rewards, such as Kuva or an Exilus Adapter, and game-wide boosters such as double resource drops, both under In-game events. The running Nightwave season and when it ends have their own filter. <!-- app-note {"id":"calendar-world-events","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux, including Steam Deck, are available in the assets below.

## 0.10.105 - 2026-11-20

# 📈 TennoWorth Desktop 0.10.105

TennoWorth Desktop 0.10.105 is ready.

This release is for anyone who sells ranked mods and arcanes or keeps a long routine. My orders no longer compares a maxed listing with rank-0 prices, so it stops calling good listings overpriced, and it now also points out listings priced well below the market. You choose which of these checks it shows. Daily and weekly routine items can be edited and moved, and every screen is now translated into all 15 languages. Thanks to Lawr on the TennoWorth Discord, who reported the ranked pricing and suggested editing routine items.

## Changelog (6)

### Selling

- **Ranked listings are judged at their own rank** A maxed mod or arcane in My orders was compared with rank-0 prices and flagged as far overpriced. It is now compared with asks at its own rank, and with the market's max-rank figures as they arrive. Reported by Lawr on the TennoWorth Discord. <!-- app-note {"id":"ranked-order-health","kind":"fixed"} -->
- **Listings priced too low are flagged** My orders now marks a listing priced well below the lowest other ask, or below your own price rule, and says about how much platinum each one leaves on the table. Suggested by Lawr on the TennoWorth Discord. <!-- app-note {"id":"underpriced-check","kind":"improved"} -->
- **Whole-platinum price targets** Prices suggested by your price rule are rounded to whole platinum, the only prices warframe.market accepts. <!-- app-note {"id":"rule-whole-plat","kind":"fixed"} -->
- **Choose which listing checks to see** Settings → Selling sets how many platinum a listing may sit above your suggested price before it is called overpriced, and which problems My orders points out. <!-- app-note {"id":"listing-check-settings","kind":"improved"} -->

### Routines

- **Edit and move daily and weekly items** Each daily or weekly item can be renamed in place and moved up or down, and each list now holds up to 20 items. Suggested by Lawr on the TennoWorth Discord. <!-- app-note {"id":"routine-edit-move","kind":"improved"} -->

### Languages

- **Every screen translated** The screens that still showed English in other languages are now translated in all 15 languages. Corrections from native speakers are welcome. <!-- app-note {"id":"translations-complete","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.10.104 - 2026-11-17

# 🎨 TennoWorth Desktop 0.10.104

TennoWorth Desktop 0.10.104 is ready.

This is a small fix for everyone on 0.10.103. Scrolling far down Settings could slide the whole app up and leave an empty band under it; the page now stays put. The window also opens tall enough to show every view in the sidebar.

## Changelog (2)

### Appearance

- **Settings no longer slides the app up** Scrolling far down Settings could move the whole app up and leave an empty space under it until you scrolled back. Only the view scrolls now, and the sidebar stays in place. <!-- app-note {"id":"settings-page-scroll","kind":"fixed"} -->
- **The window opens with the whole sidebar** TennoWorth now opens tall enough to show every view and the links at the foot of the sidebar. On a shorter screen it opens at the screen's height, and you can still make it smaller. <!-- app-note {"id":"window-opens-full-sidebar","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.10.103 - 2026-11-17

# 💰 TennoWorth Desktop 0.10.103

TennoWorth Desktop 0.10.103 is ready.

This release is for anyone who sells. You can now choose how the app suggests prices, such as one platinum over the 90-day average, and the advice reads more of the market: it tells a dip worth waiting out from a sell-off, flags crowded books, and finds bargains for Watches. Routines are now yours to shape, with Warframe's daily and weekly activities one click away, and Settings is reorganised into foldable sections. Thanks to Lawr on the TennoWorth Discord, who suggested the price offsets and the routine activities.

## Changelog (11)

### Selling

- **Choose how prices are suggested** Settings → Selling sets the suggested price: the lowest other ask, the average of the 5 or 20 cheapest asks, the 48-hour average or the 90-day median, plus or minus up to 50 platinum. New listings, live price checks and My orders all follow it and name it. Suggested by Lawr on the TennoWorth Discord. <!-- app-note {"id":"price-rule","kind":"improved"} -->
- **Troll asks are skipped** A live ask under a third of the item's usual price is skipped for the next one. The price shown is marked with an asterisk, and its tooltip names the ask that was skipped. <!-- app-note {"id":"live-troll-skip","kind":"improved"} -->
- **Hold or sell-off** A price near the bottom of its 90-day range on ordinary trading usually recovers within a month, and the advice now says how often. On three times the usual trading it is marked Drop instead, because waiting is then a gamble. <!-- app-note {"id":"hold-drop-split","kind":"improved"} -->
- **Crowded books** When the 20 cheapest asks sit close together, the row is tagged Crowded: buyers take the cheapest, so match the lowest ask. <!-- app-note {"id":"crowded-tag","kind":"improved"} -->
- **Weekend note** From Thursday to Sunday a line under Top picks notes that weekends see more trades, so listings tend to sell faster. Prices barely change by weekday, so it promises speed, not a better price. <!-- app-note {"id":"weekend-line","kind":"improved"} -->
- **Bargains in Watches** Watches lists possible bargains from the latest market data: an ask well under the usual price, or a buyer bidding above the cheapest ask. Each reads "not checked" until Check live confirms or retires it. <!-- app-note {"id":"watches-bargains","kind":"improved"} -->

### Routines

- **Add Warframe's activities to your lists** The daily and weekly lists offer the game's activities to add with one click, such as The Icebind, the 1999 Calendar, Palladino's weekly offerings, Netracells and Bird 3's Archon Shard. You can also add your own items or remove any you skip. Suggested by Lawr on the TennoWorth Discord. <!-- app-note {"id":"routine-picker","kind":"improved"} -->
- **Routine resets on the Calendar** Each list with something still open shows its next reset on the Calendar, with what is left and a link back to Routines. <!-- app-note {"id":"routines-calendar","kind":"improved"} -->

### Appearance

- **Settings in foldable sections** Settings is grouped into titled sections in order of use, each with a Show and Hide toggle that is remembered. Links into Settings open the section they point to. <!-- app-note {"id":"settings-sections","kind":"improved"} -->
- **Cleaner symbols and dividers** Arrows and markers come from one bundled font instead of whatever the system had, and dividers in the light theme are solid faded lines instead of uneven dots. <!-- app-note {"id":"plex-math-solid-rules","kind":"improved"} -->

### Safety

- **Date handling replaced** The component the app used to read and write dates is no longer maintained, so it is replaced with a maintained one. Dates and times read the same as before. <!-- app-note {"id":"jiff-dates","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.10.102 - 2026-11-15

# 🔒 TennoWorth Desktop 0.10.102

TennoWorth Desktop 0.10.102 is ready.

This is a small release for everyone. TennoWorth now has a Discord server, linked from the top of the app, where you can ask questions, report problems and help test new features. It also updates a networking component to fix three published security issues.

## Changelog (2)

### Community

- **TennoWorth has a Discord** A Discord link now sits next to GitHub at the top of the app. Join to ask questions, report problems, suggest improvements or help test, including on Linux and the Steam Deck. <!-- app-note {"id":"discord-link","kind":"improved"} -->

### Safety

- **Network security fixes** A component the app uses for network connections is updated to fix three published security issues, one of which could make it use too much memory. <!-- app-note {"id":"quinn-rustsec-2026-11","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.10.101 - 2026-11-11

# 🔒 TennoWorth Desktop 0.10.101

TennoWorth Desktop 0.10.101 is ready.

This release is for anyone who lists on warframe.market from the app. A listing batch that is interrupted, by a crash, a dropped connection or a refusal from the market, now recovers cleanly instead of leaving you unsure what was sent. It also makes the app more careful with your data and, on Linux, with the permission it uses to read your inventory.

## Changelog (5)

### Listing

- **Interrupted listings recover on Resume** If the app stopped while a listing was being sent, Resume now checks your current orders first. A listing that never arrived is sent again, one that did arrive is confirmed without a duplicate, and My Orders reloads afterwards. When the app cannot tell, it says so and points you to My Orders. <!-- app-note {"id":"listing-resume-reconcile","kind":"fixed"} -->
- **A refused batch no longer blocks the next one** A batch the market or the app refused before anything was sent used to stay saved, where it could be neither resumed nor replaced. Each refused item now shows its reason and the batch is finished. <!-- app-note {"id":"listing-refused-batch","kind":"fixed"} -->
- **Sign-out waits for a saved batch** Signing out of warframe.market is refused while an unfinished listing batch is saved, so the batch cannot be stranded. Resume or discard it first. Order edits are also checked before they are sent. <!-- app-note {"id":"listing-logout-pending","kind":"improved"} -->

### Safety

- **Your data is backed up before it changes** Before an update changes the app's database, the app saves a copy next to it and keeps the last three. An older version of the app now refuses to open data written by a newer one instead of risking damage to it. <!-- app-note {"id":"db-backup-before-migration","kind":"improved"} -->
- **The inventory scan holds less privilege on Linux** On systems where the scan needs a granted capability, the app now uses it only for the moment it opens the game's memory and holds nothing the rest of the time. An existing grant keeps working. <!-- app-note {"id":"linux-ptrace-scoped","kind":"improved","platforms":["linux"]} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.10.100 - 2026-11-09

# 🐧 TennoWorth Desktop 0.10.100

TennoWorth Desktop 0.10.100 is ready.

The relic overlay now reads reward names that wrap onto two lines, such as a Prime chassis blueprint shown over its bright helmet, and it is faster to appear after a relic opens. On Linux, this version needs a 2024-or-newer system: glibc 2.39 or newer, which means Ubuntu 24.04, Debian 13, Fedora 40, Linux Mint 22 or a later release. Rolling distributions such as Bazzite, CachyOS and Arch are fine. On Ubuntu 22.04, Linux Mint 21, Debian 12 or older, stay on 0.9.102: this version will not start there.

## Changelog (4)

### Relic overlay

- **Two-line reward names are recognized** A reward whose name wraps onto two lines, like "Wisp Prime - Châssis (Schéma)", showed "Reward not recognized" when it was drawn over bright item art. The overlay now reads only the text lines of each title, at a larger size, and recognizes it in every game language. Thanks to @Owlcricket for reporting it and offering to test. <!-- app-note {"id":"relic-two-line-titles","kind":"fixed"} -->
- **Rewards appear sooner and more reliably** When a relic opens, the game logs the rewards before it draws their names. The overlay now waits for the names instead of spending its attempts on the loading screen, so it shows all four rewards on its first look. <!-- app-note {"id":"relic-wait-for-names","kind":"improved"} -->

### Linux

- **Newer text recognition** The Linux app now uses Tesseract 5, which reads reward names over bright item art that the previous version could not. <!-- app-note {"id":"linux-tesseract-5","kind":"improved","platforms":["linux"]} -->
- **Linux needs glibc 2.39 or newer** This version needs Ubuntu 24.04, Debian 13, Fedora 40, Linux Mint 22 or a later release. Settings → Updates shows the glibc version your system has. On older systems, keep 0.9.102, which is still available on the releases page. <!-- app-note {"id":"linux-glibc-2-39","kind":"action","platforms":["linux"]} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below. On Linux, check that your system meets the requirement above before you update.

## 0.9.102 - 2026-11-08

# 🌍 TennoWorth Desktop 0.9.102

TennoWorth Desktop 0.9.102 is ready.

This release is for French players. A French player told us nobody says "au Coffre" for vaulted Primes, so the French version now uses the word players use in game chat: Vaulted.

## Changelog (1)

### Languages

- **"Vaulted" in French** The French badges, filters, tooltips and calendar entries said "au Coffre". They now say Vaulted, the word French players use, with "Vault imminent" for parts about to be vaulted. <!-- app-note {"id":"fr-vaulted","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.9.101 - 2026-11-07

# 🏷️ TennoWorth Desktop 0.9.101

TennoWorth Desktop 0.9.101 is ready.

This release tidies the Sell view's tags for anyone with a large inventory. Some 170 tags used to wrap across several lines above the table; now the main ones fit on one line, the rest wait in a grouped list you can search, and the filters no longer jump while you switch between them.

## Changelog (2)

### Sell

- **Tags on one line, the rest grouped** The Sell view keeps the main item types and slots on one line. "+ more" opens every other tag, grouped by type, slot, rarity, relic era, companions and the mods for one Warframe, weapon or companion, with a box that finds a tag by any part of its name or the start of its words. Companion breeds count as their species, so a Huras Kubrow's precepts are kubrow mods, and names read as the game writes them. <!-- app-note {"id":"tag-groups","kind":"improved"} -->
- **Filters stay where you click** Switching tags or filters used to move the tag line, because the Top picks above it changed height. The line you are using now stays put, and a tag picked from the list stays in place until the list closes. <!-- app-note {"id":"sell-filters-still","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.9.100 - 2026-11-07

# 🌍 TennoWorth Desktop 0.9.100

TennoWorth Desktop 0.9.100 is ready.

This release speaks your language: the whole app is translated into every language Warframe offers except Thai, plus European Portuguese, and the relic reward overlay reads rewards in the game's language. The translations are first drafts and improve as players report wording. It also brings a resizable sidebar that folds into an icon rail, and lets you crack a relic the advice says to keep.

## Changelog (5)

### Languages

- **TennoWorth in your language** On first launch the app asks which language to use, with your game's language already picked, and switches as you move through the list. Change it any time in Settings › Appearance. Every language is a first draft: if something reads wrong, report it from the Translation review form on GitHub. <!-- app-note {"id":"app-languages","kind":"improved"} -->
- **Rewards read in the game's language** The relic reward overlay now reads reward names in the language Warframe runs in, so it works when the game isn't in English. Settings › Relic overlay can set a different language. <!-- app-note {"id":"reward-languages","kind":"improved"} -->

### Relics

- **Crack a relic anyway** Under a Sell intact or Refine verdict, a button lets you crack that relic anyway. The expected value and totals follow your choice, and the original advice stays visible. <!-- app-note {"id":"crack-anyway","kind":"improved"} -->

### Layout

- **Resizable sidebar and icon rail** Drag the sidebar's edge to resize it, or narrower to fold it into icons with their counts underneath. The size is remembered. The window is now at least 1200px wide, so no view scrolls sideways. <!-- app-note {"id":"sidebar-rail","kind":"improved"} -->
- **Status menu arrows no longer change your status** Moving through the status menu with the arrow keys used to change what buyers saw on warframe.market. Arrows now only move between choices; Enter picks one. <!-- app-note {"id":"status-menu-arrows","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.117 - 2026-11-06

# 🎮 TennoWorth Desktop 0.8.117

TennoWorth Desktop 0.8.117 is ready.

This release lets a price watch reach you while you play: a fired watch can show as a small card over Warframe, with a ready whisper to paste into chat. Dropdowns now match the app's look on every system, price watches ask warframe.market for less, and the presence settings explain what Online in game promises other traders.

## Changelog (4)

### Trading

- **Price watches can show over the game** Turn on In game for price watches in Settings › Notifications. While Warframe is the focused window, a fired watch shows a short card over the game instead of a desktop popup. If you allow it, the card copies a warframe.market whisper for that player, so you press Ctrl+V in chat. Back in the app, a banner keeps the offer for 15 minutes. On Linux the card needs Warframe running through XWayland, as Steam's Proton does. <!-- app-note {"id":"watch-card-over-game","kind":"improved"} -->
- **Lighter price watches** While the live order feed is running, watches are rechecked once an hour instead of every 10 minutes, and the app keeps up to 30 watches. If you already have more, the first 30 are checked; delete some to add new ones. The watch list shows how many of the 30 you use. <!-- app-note {"id":"lighter-price-watches","kind":"improved"} -->
- **What Online in game promises** Presence settings now explain that warframe.market treats Online in game as a promise to answer whispers and trade within 15 minutes, so set Invisible when you can't trade. <!-- app-note {"id":"presence-online-promise","kind":"improved"} -->

### Appearance

- **Dropdowns match the app** Every dropdown is now drawn in the app's own style in both themes, instead of the white system box Linux showed. They work with the keyboard as before. <!-- app-note {"id":"drawn-dropdowns","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.116 - 2026-11-03

# 🎨 TennoWorth Desktop 0.8.116

TennoWorth Desktop 0.8.116 is ready.

This release removes sideways scrolling from tables: every table now fits the window, hides its least important columns when space runs out, and tells you which ones it hid. It also moves the item-picture credit next to the setting that turns pictures on.

## Changelog (2)

### Appearance

- **Tables fit the window without scrolling sideways** Every table first tightens and wraps its text. If that is not enough, it hides its least important columns and names them in a line under the table. Item, Own, the price and Stack value always stay, and widening the window brings hidden columns back. <!-- app-note {"id":"tables-fit-without-scrolling","kind":"improved","supersedes":["tables-fit-window"]} -->
- **The picture credit moved to Settings** The Warframe Wiki credit for item pictures now sits under Settings › Item lists, beside the Visual and Compact switch, instead of in the sidebar. <!-- app-note {"id":"picture-credit-in-settings","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.115 - 2026-11-03

# 🎨 TennoWorth Desktop 0.8.115

TennoWorth Desktop 0.8.115 is ready.

This release gives the app a new ink-and-paper look with item pictures in your lists, makes every table fit the window, and makes Sell, Relics and the evening digest agree with each other about what is worth selling.

## Changelog (7)

### Appearance

- **A new look with item pictures** The app has a new ink-and-paper style, a keyboard legend, and a Visual list display that shows each item's picture next to its name. Switch to Compact in Settings or above the Sell table to hide them. Pictures come from the Warframe Wiki through TennoWorth and are kept on your computer after the first view. <!-- app-note {"id":"ink-paper-item-pictures","kind":"improved"} -->
- **Tables fit the window** Wide tables scroll inside their own box and fade at the edge when more columns sit beyond it. My orders keeps its fix and Confirm buttons in view, and Ledger and Trade Session fit a 1200 px window. <!-- app-note {"id":"tables-fit-window","kind":"fixed"} -->

### Selling

- **Relic totals follow your decision** A relic marked Sell intact is valued at copies times its sell price, and the total adds up each row's own decision. <!-- app-note {"id":"relic-totals-follow-decision","kind":"fixed"} -->
- **Sell shows how many items it is showing** The Sell view shows the filtered count against your whole inventory, with a hint that says which default filters apply. <!-- app-note {"id":"sell-filtered-count","kind":"improved"} -->
- **The evening digest matches Top picks** The digest now uses the same rules as Top picks, so it no longer suggests items that Top picks would hold back. <!-- app-note {"id":"digest-matches-top-picks","kind":"fixed"} -->
- **Today's trades at a glance** Top picks show the day's remaining trades as a gauge, list picks after the daily reset in one batch, and recount when warframe.market locks or unlocks. <!-- app-note {"id":"top-picks-trade-gauge","kind":"improved"} -->

### Trading

- **Ranked mod sales update the right listing** Selling a ranked mod now adjusts the listing for that rank and counts toward that listing's outcome. <!-- app-note {"id":"ranked-mod-sale-listing","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.114 - 2026-10-31

# 🔒 TennoWorth Desktop 0.8.114

TennoWorth Desktop 0.8.114 is ready.

Inventory scans no longer fill the market request queue with repeated quantity checks. This release also reduces background work and verifies downloaded market data before replacing your cached copy.

## Changelog (6)

### Reliability

- **Stable quantities after a scan** Fixed repeated quantity refreshes that could fill the market queue and make availability warnings flicker. Draft listing edits stay intact while quantities refresh. <!-- app-note {"id":"stable-scan-quantity-refresh","kind":"fixed"} -->

- **Account controls stay on the right** Sign in, Unlock and trade-status controls remain right-aligned when a narrow header wraps onto another row. <!-- app-note {"id":"account-control-header-wrap","kind":"fixed"} -->

### Performance

- **Less repeated work** Planners send smaller requests, quantity refresh bursts share their work, and hidden Settings and dismissed update notes stop unnecessary checks. <!-- app-note {"id":"smaller-planner-idle-work","kind":"improved"} -->

### Security

- **Verified market downloads** Market snapshots and price history must carry the server's valid signature before replacing cached data. If verification fails, the app keeps its previous copy. <!-- app-note {"id":"verified-market-artifacts","kind":"improved"} -->
- Collector updates are signed and verified before installation on the server.
- Public statistics reads have separate quotas from anonymous check-ins and price submissions, so read traffic cannot spend the submission allowance.

## Updating

TennoWorth checks for updates automatically. Downloads are available below.

## 0.8.113 - 2026-10-30

# ⚡ TennoWorth Desktop 0.8.113

TennoWorth Desktop 0.8.113 is ready.

This release is for everyone who keeps the app open while playing. It does far less in the background, so it uses much less memory and stops checking your warframe.market listings every 30 seconds while you are in game, and the tray and overlay now count your items the same way the inventory table does.

## Changelog (3)

### Performance

- **Lighter while you play** The app no longer re-reads the whole market snapshot every few seconds or scans every running program to find the game. Memory use stays flat instead of climbing toward 800 MB, and it uses almost no processor time in the background. <!-- app-note {"id":"lighter-background-work","kind":"improved"} -->
- **Fewer warframe.market requests while minimised** Listed and protected quantities refresh when something changes them: a trade, a scan, signing in, or showing the window again. They still refresh every 30 seconds while a listing review or Trade Session is open, and otherwise every five minutes while the window is visible. <!-- app-note {"id":"fewer-order-checks","kind":"improved"} -->

### Inventory

- **Tray and overlay counts match the inventory table** The tray, Trade Session and relic overlay now recognise items with the same rules as the inventory table, so refined relics are no longer counted as intact ones. <!-- app-note {"id":"one-item-resolver","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.112 - 2026-10-28

# 🎨 TennoWorth Desktop 0.8.112

TennoWorth Desktop 0.8.112 is ready.

This release makes the app easier to read at a glance. The Ledger now charts what you earn each week, sell-now suggestions stop recommending items that are near their lowest price in 90 days, and riven price bands, the Baro budget and dates across the app are clearer.

## Changelog (8)

### Selling

- **Sell-now suggestions skip items near their 90-day low** Top Picks, Fast Cash and Plat per Trade no longer suggest an item the table marks HOLD. Trade Session says why it was left out, and Clear Inventory and Max Value still include it. <!-- app-note {"id":"hold-out-of-sell-now","kind":"improved"} -->
- **Clear results after sending listings** The result line after a batch reads "2 created · 1 updated." without stray spaces, and the Ledger, My orders and Sell tables keep a space on both sides of every separator. <!-- app-note {"id":"tidy-separators","kind":"fixed"} -->

### Ledger

- **See your earnings week by week** A chart shows the platinum you made from sales each week, with the current week marked as still running, a line at your typical week, and a table with the exact values. <!-- app-note {"id":"ledger-weekly-chart","kind":"improved"} -->
- **Top sellers and listing outcomes at a glance** Your best-selling items are ranked as bars, and how your listings sold is shown as meters that are open by default. <!-- app-note {"id":"ledger-sellers-outcomes","kind":"improved"} -->

### Market views

- **Riven price bands drawn as a range** Each riven's weekly price band shows where the typical price sits between the lowest and highest, on the same scale for every riven, with the numbers still beside it. <!-- app-note {"id":"riven-band-range","kind":"improved"} -->
- **Baro budget as a meter** Baro shows how many of the ducats you need your spare parts would cover, and item names are easier to read. A million credits now reads 1M. <!-- app-note {"id":"baro-budget-meter","kind":"improved"} -->

### Everywhere

- **One date format and a steady header** Dates read the same way everywhere, such as "Oct 28, 12:17 PM", Ledger totals use thousands separators, and the header no longer grows when you open My orders or Trade Session. <!-- app-note {"id":"dates-and-steady-header","kind":"improved"} -->
- **Calendar reminders open the calendar** The Open calendar button on a calendar reminder used to open Routines. It now opens Calendar. <!-- app-note {"id":"calendar-reminder-target","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.111 - 2026-10-28

# 🔒 TennoWorth Desktop 0.8.111

TennoWorth Desktop 0.8.111 is ready.

This release tightens what the app trusts and keeps your settings safer. A damaged sign-in file no longer closes the app, scan updates are only accepted when they are signed, and the in-game overlay can no longer reach anything beyond its own result. Old per-item keep amounts now live in your protection plan, and the local database writes faster.

## Changelog (5)

### Security

- **Keep running when the saved sign-in is damaged** A corrupted or truncated sign-in file used to close the app. The app now reports the file as damaged and keeps running, and signing in again replaces it. <!-- app-note {"id":"damaged-sign-in-file","kind":"fixed"} -->
- **Accept only signed scan updates** Inventory-scan definitions downloaded after release are installed only when their signature checks out, so a tampered file cannot change what the scanner reads. <!-- app-note {"id":"signed-scan-definitions","kind":"improved"} -->
- **Limit the relic overlay to its own result** The in-game overlay window can now only read the relic result it shows, and none of the app's other actions. <!-- app-note {"id":"overlay-least-access","kind":"improved"} -->

### Inventory

- **Keep amounts from older versions move into your protection plan** Per-item keep amounts saved by older versions are carried into the protection plan, keeping the larger value when both exist, so nothing you set aside is listed by surprise. <!-- app-note {"id":"keeps-into-protection-plan","kind":"improved"} -->
- **Prices read the same everywhere** The relic planner, Baro and the results table now show platinum with the same separators as the rest of the app, so large prices such as 12,500 are easy to read. <!-- app-note {"id":"consistent-plat-format","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.110 - 2026-10-26

# ⚡ TennoWorth Desktop 0.8.110

TennoWorth Desktop 0.8.110 is ready.

If you have a large inventory, TennoWorth now keeps up with you. Baro, Set picks and Trade Session used to freeze the window for a second or more while they worked out their suggestions; they now open without a pause, and the app starts about twice as fast while using less memory.

## Changelog (2)

### Speed

- **Open Baro, Set picks and Trade Session without a freeze** With a large inventory these views paused the window for over a second while they calculated. They now open straight away, and build-or-buy comparisons are worked out when you open them. <!-- app-note {"id":"large-inventory-views-responsive","kind":"improved"} -->
- **Start faster with a large inventory** The app is ready about twice as fast after launch and uses less memory, because it no longer copies the whole price list for every calculation. <!-- app-note {"id":"large-inventory-startup","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.109 - 2026-10-26

# 🟢 TennoWorth Desktop 0.8.109

TennoWorth Desktop 0.8.109 is ready.

If you sell through warframe.market, the status corner of the window now shows what to do next without opening anything: sign in, unlock, or go online when you are hidden while playing. Most buyers only see online sellers, so being Invisible in game quietly costs sales. Linux users who run the AppImage through firejail or an app center can now start it.

## Changelog (4)

### Trade status

- **Go online in one click while playing** When Warframe is running and your warframe.market status is Invisible, the status corner turns amber and offers Go online, which sets you Online in game. Invisible after the game closes stays calm, because that is what Follow the game is meant to do. <!-- app-note {"id":"presence-go-online-while-playing","kind":"improved"} -->
- **See the next step when signed out or locked** The status corner now names the state and offers Sign in or Unlock as a button, instead of a plain word you had to guess was clickable. <!-- app-note {"id":"presence-auth-step","kind":"improved"} -->
- **Recognise the status menu at a glance** Your warframe.market status is outlined like the other menus, an Auto tag marks a status Follow the game is managing, and an account warframe.market refuses now reads Verify account. <!-- app-note {"id":"presence-menu-readable","kind":"improved"} -->

### Linux

- **Run the AppImage from a root mount** Sandboxes such as firejail's AppImage mode and app centers that mount the AppImage as another user can now start TennoWorth. <!-- app-note {"id":"appimage-root-mount","kind":"fixed","platforms":["linux"]} -->

## Updating

TennoWorth checks for updates automatically. Downloads are available below.

## 0.8.108 - 2026-10-23

# 🔒 TennoWorth Desktop 0.8.108

TennoWorth Desktop 0.8.108 is ready.

This security update refreshes certificate verification and the async runtime, and fixes two failures in optional price sharing: deleting recent reports while an upload is running, and retrying a report batch near the weekly limit.

## Changelog (4)

### Security

- **Use updated certificate verification** The app's TLS libraries and trusted certificate list now reject newly distrusted certificate chains. <!-- app-note {"id":"tls-distrusted-intermediates","kind":"fixed"} -->
- **Use a patched async runtime** Tokio is updated to a release that fixes an unsound Unix file-descriptor constructor in the async I/O layer. <!-- app-note {"id":"tokio-asyncfd-io-safety","kind":"fixed"} -->

### Price sharing

- **Delete recent reports without resending queued trades** Deletion waits for an active upload to finish and excludes trades already recorded from later uploads, including when deletion needs another attempt. New trades remain eligible while sharing is enabled. <!-- app-note {"id":"price-reports-delete-queue","kind":"fixed"} -->
- **Keep sharing after a delivery retry** Sending an already accepted report batch again no longer consumes extra weekly quota, so a lost acknowledgement does not block later reports at the limit. <!-- app-note {"id":"price-reports-idempotent-cap","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically. Downloads are available below.

## 0.8.107 - 2026-10-20

# 🎨 TennoWorth Desktop 0.8.107

TennoWorth Desktop 0.8.107 is ready.

Everything that matters for a sale now reads and sits better: larger type on a calm layout, related controls grouped where you use them, and keyboard navigation for the whole window. If you work through long sell lists, the reduced scanning and mouse travel add up.

## Changelog (3)

### Workspace

- **Related actions sit together** Trade-session goals keep their budget beside them, price and review actions sit by the batch totals, and keep-rule controls join the table filters. <!-- app-note {"id":"workspace-grouping","kind":"improved"} -->

### Readability

- **Larger, clearer text** Interface headings and labels use a condensed face and a larger shared text scale, so item names, prices and controls stay comfortable at 1440p and in narrow windows. <!-- app-note {"id":"readable-type-scale","kind":"improved"} -->

### Keyboard

- **Keyboard navigation, shortcut help and a view picker** Move through the app without the mouse, open the shortcut reference, and switch views from one control. Shortcut preferences stay on your device. <!-- app-note {"id":"keyboard-navigation","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.106 - 2026-10-14

# ⚡ TennoWorth Desktop 0.8.106

TennoWorth Desktop 0.8.106 is ready.

This release keeps the app quick as your history grows. The status bar no longer draws over itself at some window sizes, scrolling long tables takes far less work, and long lists such as your trade ledger open a page at a time instead of all at once.

## Changelog (5)

### Layout

- **Read the status bar at any window size** At some window widths the scan details and the Refresh button drew over the market age at the top of the window. The status bar now moves an item to a second line instead. <!-- app-note {"id":"status-bar-overlap","kind":"fixed"} -->

### Speed

- **Scroll long tables more smoothly** The background grid and the dotted table lines now take a fraction of the work to draw while you scroll, most noticeably on long tables such as Meta Drift. <!-- app-note {"id":"lighter-scrolling","kind":"improved"} -->
- **Open long histories quickly** Ledger, Rivens and Notifications show 100 entries at a time with Prev and Next, instead of every entry at once. <!-- app-note {"id":"long-history-pages","kind":"improved"} -->
- **Type in the Opportunities filter without lag** The table updates once you pause typing, rather than after every key. <!-- app-note {"id":"sell-filter-pause","kind":"improved"} -->

### Security

- **Keep connections to warframe.market up to date** The library that secures the app's connections is updated to a release that fixes four newly published security issues. <!-- app-note {"id":"rustls-0-23-46","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.105 - 2026-10-13

# 🩹 TennoWorth Desktop 0.8.105

TennoWorth Desktop 0.8.105 is ready.

This release makes live prices and market data more trustworthy. Live prices now belong to the warframe.market account that checked them, so switching accounts can no longer show you another account's figures, and a damaged market snapshot can no longer stop the app from picking up new prices.

## Changelog (4)

### Live prices

- **Switch accounts without seeing the old account's live prices** Live prices depend on your login: its platform, and which orders are your own. My orders, Trade Session and listing review now drop live prices when you sign in, sign out or switch accounts, including a check that was still running. <!-- app-note {"id":"live-prices-per-account","kind":"fixed"} -->
- **See the right progress for each live check** Two live checks running at once, for example in My orders and Trade Session, each count their own items instead of showing each other's progress. <!-- app-note {"id":"live-check-progress","kind":"fixed"} -->
- **Know how old your live prices are** My orders says when the live prices it shows were taken, so prices checked before you left the view are not mistaken for fresh ones. <!-- app-note {"id":"live-prices-time","kind":"improved"} -->

### Market data

- **Keep getting new prices after a bad download** An incomplete market snapshot is set aside in favour of the app's built-in one, and a snapshot stamped with a date far in the future no longer blocks newer data. The next refresh replaces either. <!-- app-note {"id":"market-snapshot-checks","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.104 - 2026-10-13

# 📅 TennoWorth Desktop 0.8.104

TennoWorth Desktop 0.8.104 is ready.

Warframe prices move around dates: Baro's visits, Prime Resurgence rotations, vaulting and the updates DE announces. A new Calendar view puts them in one place, so you can see what is coming and which of your items it touches before it happens.

## Changelog (4)

### Calendar

- **See what is coming in one Calendar** A new Calendar view, next to Routines, lists Baro's visits, Prime Resurgence rotations, in-game events, estimated vaulting and TennoWorth notices. Board counts down to the next confirmed moment, Month shows a wall calendar and Lanes lines up overlapping rotations. Estimated dates are marked as estimates and never counted down. <!-- app-note {"id":"calendar-view","kind":"improved"} -->
- **Know which events touch what you hold** Events say how many of your scanned items they affect, so a Resurgence rotation or an estimated vaulting shows its reach in your inventory. <!-- app-note {"id":"calendar-held-items","kind":"improved"} -->
- **Find the dates DE announces** Devstreams, updates and Prime Access dates appear in the Calendar as DE announces them, each with a link to the post that announced it. <!-- app-note {"id":"calendar-official-dates","kind":"improved"} -->

### Security

- **Stay current with network security fixes** A networking library the app depends on is updated with fixes for three published issues. <!-- app-note {"id":"quinn-proto-0-11-18","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.103 - 2026-10-12

# 📣 TennoWorth Desktop 0.8.103

TennoWorth Desktop 0.8.103 is ready.

Some market changes come with a deadline, and missing one costs Ducats or Platinum. TennoWorth can now show short, sourced notices about them, starting with DE's reduction of the Bronco Prime Barrel from 45 to 25 Ducats on 15 October 2026 at 15:00 UTC.

## Changelog (2)

### Market

- **See time-limited market changes before they happen** A notice above your workspace states the change, its exact deadline and a link to the official source. Dismiss it and it stays dismissed; it disappears by itself when the deadline passes or the notice is withdrawn. <!-- app-note {"id":"market-announcements","kind":"improved"} -->
- **Get one notification for each announcement** New announcements are kept in notification history and, if popups are on, appear once as a desktop notification. Choose how they reach you under Settings → Notifications → Market announcements. <!-- app-note {"id":"market-announcement-notifications","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.102 - 2026-10-10

# 🎨 TennoWorth Desktop 0.8.102

TennoWorth Desktop 0.8.102 is ready.

The app is easier to scan and stays where you left it. Sell puts its decision controls and top picks earlier on the page, the main views share a clearer layout, and switching views keeps your searches, drafts and scroll position. Loading, refreshing and listing leave more context in place so the next action is easier to follow.

## Changelog (7)

### Layout

- **Find the same layout across the app** Sell, Set picks, Relics, Rivens, My orders and Ledger share clearer headings, tables and readable text, with a compact status strip that shows ongoing work. <!-- app-note {"id":"shared-app-frame","kind":"improved"} -->
- **Reach the selling decision sooner** Sell puts the filters that shape your picks and Top Picks earlier on the page, keeping the first useful actions within reach on smaller windows. <!-- app-note {"id":"sell-decision-above-fold","kind":"improved"} -->

### Continuity

- **Return to the view where you left it** Switching views preserves searches, unfinished edits and each view's scroll position. Settings section links still take you to the requested section. <!-- app-note {"id":"retained-view-state","kind":"improved"} -->
- **Keep the workspace steady during startup** Restoring your saved scan shows a workspace placeholder instead of briefly showing the first-run page. <!-- app-note {"id":"steady-startup-workspace","kind":"fixed"} -->
- **Keep order information through a failed refresh** My orders refreshes when you return while retaining readable rows and price drafts if the request fails. <!-- app-note {"id":"orders-refresh-continuity","kind":"fixed"} -->
- **See a trace of your listing actions** Sell keeps a receipt after listing, including the item's variant, so you can follow what changed after the review closes. <!-- app-note {"id":"sell-listing-receipts","kind":"improved"} -->
- **Keep the next row under your cursor** A new scan keeps the current row order and offers an explicit re-sort instead of moving the next action while you work. <!-- app-note {"id":"stable-sell-row-order","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.101 - 2026-10-09

# 🟢 TennoWorth Desktop 0.8.101

TennoWorth Desktop 0.8.101 is ready.

Buyers on warframe.market look for sellers who are online or in game, so your status decides whether your listings are seen. You can now set it from TennoWorth, keep it for a while, or let the app follow the game: online in game while Warframe runs, and invisible when it closes. Updates can also be installed straight from Settings.

## Changelog (5)

### Trading

- **Set your warframe.market status from the app** Choose Online, Online in game or Invisible from the status strip, Settings or the tray, and keep it while TennoWorth runs or for 30 minutes to 4 hours. <!-- app-note {"id":"wfm-status-set","kind":"improved"} -->
- **Let your status follow the game** Off by default. When enabled, you show as online in game while Warframe runs and switch to Invisible (or Online, if you prefer) when it closes. A status changed on the website takes precedence until your next game session. <!-- app-note {"id":"wfm-status-follow-game","kind":"improved"} -->
- **Go invisible when you quit** A status the app is keeping up is set to Invisible when you quit TennoWorth or sign out, so you are not left showing online. <!-- app-note {"id":"wfm-status-invisible-on-quit","kind":"improved"} -->

### This app

- **Install updates from Settings** After Check for updates finds a new version, the same button installs it and then offers Restart now. The banner and Settings share one install, so it cannot run twice. <!-- app-note {"id":"settings-install-update","kind":"improved"} -->
- **Find the fields that start a task** The market lookup and the Sell name filter carry a quiet light sweep, and pressing / to jump to the filter briefly highlights it. Reduced-motion settings turn the motion off. <!-- app-note {"id":"field-shimmer","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.100 - 2026-10-09

# 🤝 TennoWorth Desktop 0.8.100

TennoWorth Desktop 0.8.100 lets you help show what items really sell for, and reads Warframe's new riven system properly.

You can now choose to share the prices of your platinum trades, so TennoWorth can publish what items actually sell for rather than what people ask. It is off unless you turn it on, sends no names or inventory, and can be undone. The Rivens view understands trait locking and splicing from Update 44, prices comparable rivens by their real buyouts, and shows DE's popularity data for what it is. You can also pick the colour of the app's icon.

## Changelog (11)

### Price sharing

- **Choose to share what your trades sold for** Off unless you enable it in Settings or from a one-time invitation. Only the item, quantity, price and day of platinum trades are sent, never who you traded with, your inventory or your accounts, and an item's price is published once five installs report it in a week. <!-- app-note {"id":"price-sharing-opt-in","kind":"improved"} -->
- **Delete what you shared** Delete recent reports in Settings removes this install's reports from this week and last week; older weeks are already merged into totals that link to no install. <!-- app-note {"id":"price-sharing-erase","kind":"improved"} -->

### Rivens

- **See which spliced traits a riven can make** Splice options follow DE's recipe table, and spliced traits are marked on your rivens and in listings. <!-- app-note {"id":"riven-splice-options","kind":"improved"} -->
- **Comparable rivens use real buyout prices** Auctions with only a starting bid no longer show as 1p asks, and comparisons open on rolls that share your riven's positive stats. <!-- app-note {"id":"riven-comps-buyout","kind":"fixed"} -->
- **Account for a locked trait** The offer check has a trait is locked switch that doubles the reroll cost, as cycling with a lock does since Update 44. <!-- app-note {"id":"riven-trait-lock","kind":"improved"} -->
- **Riven popularity reads correctly** DE's weekly figure is a 0-100 popularity score, not a sale count, and the offer check no longer hides most of it. <!-- app-note {"id":"riven-popularity-score","kind":"fixed"} -->
- **Report rivens the app cannot fully read yet** Each riven has Copy data, and a riven with data TennoWorth does not understand yet says so and asks for a report. <!-- app-note {"id":"riven-copy-data","kind":"improved"} -->

### Selling

- **List on WFM says what it does** The button no longer shows a batch count of 50 that was only ever the table's cap. <!-- app-note {"id":"list-on-wfm-label","kind":"fixed"} -->

### This app

- **Pick the app icon's colour** Classic blue, ink, rag, or match your colour mode, for the window, taskbar and tray. Your desktop shortcut and the installer keep the classic icon. <!-- app-note {"id":"app-icon-colour","kind":"improved"} -->
- **An occasional note about supporting TennoWorth** After an update, and then at most once a year, a note you can dismiss links to Ko-fi. Every feature stays free. <!-- app-note {"id":"support-note","kind":"improved"} -->

### Linux

- **The Column guide shows its entries again** In the Linux app the guide opened as a bare title bar; its explanations now appear. <!-- app-note {"id":"column-guide-webkitgtk","kind":"fixed","platforms":["linux"]} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.7 - 2026-10-05

# 🔍 TennoWorth Desktop 0.8.7

TennoWorth Desktop 0.8.7 makes the numbers you sell by easier to read and harder to misread.

Baro's arrival notice now tells you what is worth buying and how many ducats your items could earn, and notification history is organized by day. The Sell table explains every column in one guide, its columns say what they measure, and the prices and ages behind repricing advice are stated honestly. Small windows reach the first decision sooner, and more controls work with a keyboard and a screen reader.

## Changelog (11)

### Baro and notifications

- **Baro's arrival notice shows buying value and ducat yield** See worthwhile picks at snapshot prices and how many ducats your held items could yield. <!-- app-note {"id":"baro-arrival-value","kind":"improved"} -->
- **Notification history is easier to scan** Separate timestamps, day groups and organized Baro and daily digest details make the next action easier to find. <!-- app-note {"id":"notification-history-layout","kind":"improved"} -->

### Selling

- **One guide explains every Sell column** The small "?" beside each column header is replaced by a Column guide next to Columns, and every header can now be sorted from the keyboard. <!-- app-note {"id":"sell-column-guide","kind":"improved"} -->
- **Sell columns say what they measure** Score is now Priority, Potential is now Stack value, and Low sell is now Low ask. Stack value counts only the copies you can sell. <!-- app-note {"id":"sell-column-names","kind":"improved"} -->
- **Top picks keep List within reach** List and hide sit beside each pick, so a narrow window no longer has to scroll sideways to act on one. <!-- app-note {"id":"top-picks-actions-in-reach","kind":"improved"} -->
- **Repricing advice states its real basis** My orders shows how old the market snapshot actually is, and a reprice reads as the cut or raise to your ask. Stale-price warnings read correctly. <!-- app-note {"id":"honest-market-age","kind":"fixed"} -->

### Planning

- **Trade Session and relic numbers say what they count** Trade Session shows the trades you have left today, and a relic shows the expected value of cracking every copy you own. <!-- app-note {"id":"trade-relic-copy","kind":"improved"} -->

### Price watches

- **Watch reconnects use less data** Reconnecting the live price watch reuses the item list it already has instead of downloading the whole catalogue again. <!-- app-note {"id":"watch-reconnect-catalogue","kind":"improved"} -->

### Accessibility and layout

- **Unavailable buttons look unavailable** Buttons such as Add watch and Scan game no longer look clickable while they are disabled. <!-- app-note {"id":"disabled-primary-buttons","kind":"fixed"} -->
- **Fields and order actions are named for screen readers** Fields announce their visible labels, and order buttons name the action and the item. <!-- app-note {"id":"accessible-field-names","kind":"fixed"} -->
- **Small windows reach the first decision sooner** In narrow windows, project links and feedback move to the bottom of the page. <!-- app-note {"id":"compact-narrow-shell","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.6 - 2026-10-02

# 🧩 TennoWorth Desktop 0.8.6

TennoWorth Desktop 0.8.6 makes the relic overlay read the right thing and keeps your listings and scans safer.

The overlay now reads the game's own window even with warframe.market open in a browser, matches reward names by whole words, and looks the same on Wayland as everywhere else. Automatic listing updates after a trade never guess at a quantity, and "remember on this device" now holds even when a sign-in and an unlock overlap.

## Changelog (10)

### Relic overlay

- **The overlay reads the game, not your browser** The overlay used to capture the first window with "warframe" in its title, which could be warframe.market in a browser or a Discord channel. It now picks the game's own window. <!-- app-note {"id":"overlay-captures-game-window","kind":"fixed"} -->
- **Reward names match by whole words** A reward was sometimes matched to a shorter item name hidden inside it, so Limbo could be read as Bo. Names now match by whole words. <!-- app-note {"id":"overlay-whole-word-match","kind":"fixed"} -->
- **The Wayland overlay matches the app's colours** On Linux Wayland, the reward cards used an old colour scheme. They now use the same colours as the overlay everywhere else. <!-- app-note {"id":"wayland-overlay-palette","kind":"fixed","platforms":["linux"]} -->
- **Preview overlay works on Wayland** The Preview overlay button in Settings failed on Wayland with "no primary monitor is available". It now shows the preview on the monitor TennoWorth is on. <!-- app-note {"id":"wayland-overlay-preview","kind":"fixed","platforms":["linux"]} -->

### Selling

- **After a trade, listings are only changed when TennoWorth is sure** When a trade completes, TennoWorth lowers or removes the matching listing. It now skips any listing it cannot fully read, logs why, and never assumes a quantity of one. Listing protection refuses to go ahead when your current orders cannot be read in full. <!-- app-note {"id":"trade-close-never-guesses","kind":"fixed"} -->

### Sign-in and backups

- **"Remember on this device" sticks** Unlocking while a sign-in finished elsewhere in the app could store an out-of-date key or delete the new one, so the next launch asked for your passphrase again. The newest choice now always wins. <!-- app-note {"id":"remember-newest-wins","kind":"fixed"} -->
- **TennoWorth says when it cannot remember you** If your system has no keyring available, for example with KDE Wallet switched off, the sign-in and unlock dialogs now explain that you will be asked for your passphrase each launch and how to turn the keyring on. <!-- app-note {"id":"keyring-unavailable-note","kind":"improved"} -->
- **Backup passphrases count every character once** The 12-character minimum for export passphrases counted some symbols, such as pictographs, as two characters. It now counts characters the same way sign-in does. <!-- app-note {"id":"passphrase-counts-characters","kind":"fixed"} -->

### Reliability

- **A damaged saved inventory no longer blocks scanning** If the saved inventory on disk was corrupt, every later scan failed and the bad copy was never replaced. TennoWorth now treats it as no saved inventory, so the next scan replaces it. <!-- app-note {"id":"corrupt-inventory-survives","kind":"fixed"} -->
- **Ledger and price watches show the latest data** A slow reload could replace newer results in the Ledger and Price watches; it no longer does. <!-- app-note {"id":"stale-panel-results","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.5 - 2026-10-01

# 🔧 TennoWorth Desktop 0.8.5

TennoWorth Desktop 0.8.5 makes two things say what is actually true.

If you share the daily usage count, the terms in Settings now describe exactly what the app sends and how often it tries. The trader calendar also flags old event data on the same day the rest of TennoWorth does, instead of a day later.

## Changelog (2)

### Settings

- **Usage sharing terms match what the app does** "What is sent and what is not" said the app makes one check-in attempt a day with no retries. If a check-in does not get through, the app offers the same daily token again once a minute, at most 10 times that day, and never for a past day. The terms now say so. Nothing about what is sent has changed. <!-- app-note {"id":"usage-terms-retries","kind":"fixed"} -->

### Calendar

- **Old event data is flagged on time** The trader calendar now adds "reward data 7d old" to an event as soon as its reward data reaches seven days, the same age at which TennoWorth's market data warns. It used to stay silent until the eighth day. <!-- app-note {"id":"calendar-stale-seven-days","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.4 - 2026-09-29

# 🎨 TennoWorth Desktop 0.8.4

TennoWorth Desktop 0.8.4 reorganises Settings around what you actually come back to.

Automatic scanning, the relic overlay and notifications now lead the page, under a status strip that shows at a glance whether scanning and the overlay are running and whether you are signed in. Settings you change once, like colour mode, updates and usage sharing, sit together at the bottom.

## Changelog (3)

### Settings

- **See what is running at a glance** A status strip at the top of Settings shows automatic scan, relic overlay and warframe.market sign-in state, and each part links to its section. <!-- app-note {"id":"settings-status-strip","kind":"improved"} -->
- **Everyday settings come first** Automatic scan, the relic overlay and notifications lead the page. Colour mode, updates and usage sharing are grouped in one "This app" panel at the bottom. The overlay's Preview and Scan buttons sit in its title bar, and diagnostics are under Troubleshooting. <!-- app-note {"id":"settings-reordered","kind":"improved"} -->
- **Notification settings opens where you need it** The Notification settings button in the inbox now opens Settings at Notifications, where each alert type is one row with Inbox and Popup switches and its timing underneath. <!-- app-note {"id":"notification-settings-link","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.3 - 2026-09-28

# 🔧 TennoWorth Desktop 0.8.3

TennoWorth Desktop 0.8.3 fixes a batch of small but misleading things.

The Baro countdown now keeps counting while the app stays open, the vault advice and the "vaulting soon" tag finally agree, and automatic scans that find nothing new no longer pile up copies of your inventory or throw away a batch you are reviewing. Signing out now always sticks.

## Changelog (6)

### Baro and vaulting

- **The Baro countdown keeps counting** The arrival and departure countdowns now update every minute and flip to "here" on time, instead of freezing until the next market refresh. <!-- app-note {"id":"baro-countdown-ticks","kind":"fixed"} -->
- **Vault advice matches the "vaulting soon" tag** Hold advice before a vault now uses the same 60-day window as the "vaulting soon" tag and the Vaulted filter, so every held item shows up there. Items further out are no longer marked hold. <!-- app-note {"id":"vault-soon-60-days","kind":"improved"} -->

### Inventory and scans

- **Repeated scans no longer pile up** A scan that finds exactly the same inventory as the last one updates its time instead of saving another full copy, so a long session with automatic scans no longer grows the local database. <!-- app-note {"id":"identical-scans-reused","kind":"improved"} -->
- **A quiet scan leaves your review alone** An automatic scan that finds nothing new no longer forces you to prepare a listing batch again. <!-- app-note {"id":"identical-scan-keeps-review","kind":"fixed"} -->
- **Imports no longer show old Rivens** Importing an inventory file clears the Rivens from your previous scan instead of listing them beside the imported items. <!-- app-note {"id":"import-clears-rivens","kind":"fixed"} -->

### Sign-in

- **Signing out always sticks** Signing out while a sign-in was still finishing could bring the saved login back on the next launch. It now stays signed out, and a warframe.market outage during sign-in reports the outage rather than a confusing parse error. <!-- app-note {"id":"sign-out-sticks","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.2 - 2026-09-28

# 🐧 TennoWorth Desktop 0.8.2

TennoWorth Desktop 0.8.2 makes automatic scanning work on Linux.

Automatic scanning, added in 0.7.107, never started while Warframe ran under Proton. Settings kept promising a scan a minute away, and the inventory stayed on your last manual scan. The app now finds the game reliably, so scans run on the cadence you chose and the inventory updates on its own.

## Changelog (2)

### Automatic scan

- **Automatic scans run on Linux** With the game running under Proton, the app now recognises it as the same game from one check to the next, so the scheduled scan actually happens and the inventory header shows the new scan time. <!-- app-note {"id":"auto-scan-linux-detection","kind":"fixed","platforms":["linux"]} -->
- **Settings shows the next scan too** After an automatic scan, the status line shows when the last scan ran and when the next one is due. <!-- app-note {"id":"auto-scan-status-next","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.1 - 2026-09-27

# 🐞 TennoWorth Desktop 0.8.1

TennoWorth Desktop 0.8.1 makes bug reports say what actually went wrong.

A report sent from the app now describes a failed scan accurately. The most common scan failure, a game session the app cannot find in memory, used to be reported as a connection problem. You can report a failed warframe.market sign-in straight from the sign-in window, and before a report opens on GitHub, the app shows you which problems it includes. Reports still carry only fixed categories, never your error text, account details or inventory.

## Changelog (4)

### Bug reports

- **Scan problems are reported accurately** A report now names the real cause of a failed scan, such as Warframe not running, the game session not found in memory, or the inventory request being refused along with its HTTP status. It no longer reports a connection problem for all of them. <!-- app-note {"id":"scan-report-categories","kind":"fixed"} -->
- **Report a sign-in problem from the sign-in window** When signing in to warframe.market or unlocking your login fails, the window offers Report a bug. The report records the kind of failure, not its message. A wrong passphrase is not treated as a bug. <!-- app-note {"id":"signin-bug-report","kind":"improved"} -->
- **See what a report includes before sending it** The feedback window lists the problems a bug report will carry, such as a failed scan, automatic scan or update, in plain words. <!-- app-note {"id":"feedback-included-problems","kind":"improved"} -->
- **The app version is easy to find** The bottom of the sidebar now shows the version next to the build, and bug reports fill it in even when the update check has not answered. <!-- app-note {"id":"sidebar-version","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.8.0 - 2026-09-27

# 🔑 TennoWorth Desktop 0.8.0

TennoWorth Desktop 0.8.0 signs you in to warframe.market again.

warframe.market now puts a browser check in front of its sign-in page, which stopped the app's login from working. The app now opens warframe.market's own sign-in page instead, so your password goes only to warframe.market. This release is also signed with a new update key, so existing installs cannot update to it automatically: download it once below and install it over your current version. Your data and settings are kept, and later releases update automatically again.

## Changelog (3)

### Account

- **Sign in to warframe.market again** Signing in opens warframe.market's own page in a private window, and the app never sees your password. On Linux systems where that window cannot display the page, the app asks you to sign in with your browser and paste the session token instead. Saved logins keep working. <!-- app-note {"id":"wfm-page-signin","kind":"fixed"} -->

### Updates

- **A rejected update says what to do** If an update ever fails its signature check, the app now tells you to download the latest release once, instead of showing the updater's raw error. <!-- app-note {"id":"update-signature-guidance","kind":"improved"} -->

### Selling

- **A listed set is no longer called unowned while prices load** Before the market data finished loading, a listed prime set could briefly read as not in your inventory and be offered for deletion. The app now waits for the market data before judging it. <!-- app-note {"id":"set-ownership-while-loading","kind":"fixed"} -->

## Updating

Versions before 0.8.0 cannot update to this release automatically. Download it for Windows or Linux from the assets below and install it over your current version; your data and settings are kept. From 0.8.0 on, TennoWorth checks for updates automatically again.

## 0.7.107 - 2026-09-25

# 🔄 TennoWorth Desktop 0.7.107

TennoWorth Desktop 0.7.107 can keep your inventory current on its own.

Turn on automatic scanning and the app scans every 15, 30 or 60 minutes while Warframe is running, and never while it is closed. The app also has a quieter, more legible look, a Sell table that starts with the columns that decide a sale, and items from the latest Prime Access that now resolve on day one. Order changes are only reported once warframe.market confirms them, and a listed prime set is no longer offered for one-click deletion as "not owned".

## Changelog (9)

### Scanning

- **Scan automatically while the game is running** An opt-in setting scans every 15, 30 or 60 minutes, only while Warframe is running. A freshly launched game is given time to finish logging in first, failures are shown in Settings instead of as notifications, and nothing changes for anyone who leaves it off. <!-- app-note {"id":"auto-scan","kind":"improved"} -->
- **New Prime Access items resolve on day one** Items warframe.market lists before the community item data catches up - such as Citrine, Steflos and Corufell Prime - now resolve in inventory, with their set breakdowns and relic rewards. <!-- app-note {"id":"day-one-items","kind":"fixed"} -->

### Selling

- **Sell starts with the columns that decide a sale** The default preset shows ownership, score, price, trend, volume, advice and potential without scrolling sideways, and a Columns menu adds or removes any column per preset. The first run leads with the scan button. <!-- app-note {"id":"sell-columns","kind":"improved"} -->
- **Order changes are reported only when confirmed** A repricing, quantity change or visibility change that warframe.market did not confirm is now reported as unconfirmed instead of as done, and an interrupted batch whose outcome is unknown can always be reviewed or discarded. <!-- app-note {"id":"confirmed-order-changes","kind":"fixed"} -->
- **A listed prime set is no longer called unowned** A scan never reports a set itself, so the orders panel read a listed set as not owned and offered to delete it. It no longer does, and deleting a listing from the health fixes now asks for a second click. <!-- app-note {"id":"listed-set-ownership","kind":"fixed"} -->

### Trades

- **A trade the ledger could not save is retried** A confirmed trade that failed to record was lost for good. The log reader now holds its place until the trade is saved and offers it again, without recording it twice. <!-- app-note {"id":"trade-ledger-retry","kind":"fixed"} -->

### Account

- **Logging out always wins** A logout that landed while the app was still unlocking or signing in could be undone, leaving the app signed in. Logout now takes precedence, and a new sign-in is no longer lost when a silent unlock fails. <!-- app-note {"id":"logout-precedence","kind":"fixed"} -->

### Appearance

- **A quieter, more readable interface** Each view leads with its title, prices and trend lines are drawn to be read first, status tags share one style, light-mode text is darker, and stale market data is flagged as a caution rather than an error. <!-- app-note {"id":"interface-refresh","kind":"improved"} -->

### Market data

- **Prices never step backwards to an older snapshot** The app refuses a downloaded market snapshot older than the one it already holds, so the tray and the dashboard stay on the same, newest prices. <!-- app-note {"id":"no-older-snapshot","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.7.106 - 2026-09-20

# 🧩 TennoWorth Desktop 0.7.106

TennoWorth Desktop 0.7.106 counts the prime parts your inventory always had.

The game files an unbuilt prime part under a Blueprint path that TennoWorth did not look up, so those parts were missing from the sell view, from set planning and from the Baro ducat total - one real inventory was short nine parts and 590 ducats. They resolve now. The riven comparables drawer also explains the sample it is showing and how old each listing is, a re-checked quote stops reporting itself as fresher than it is, and the inventory-ready popup that fired after every scan is gone.

## Changelog (4)

### Inventory

- **Prime parts are no longer missing from what you own** Unbuilt prime parts are filed under a Blueprint path that TennoWorth did not recognise, so they were dropped from the owned inventory - one real inventory was short nine parts and 590 ducats. They now resolve, and they count again in the sell view, in set planning and in the Baro ducat total. <!-- app-note {"id":"blueprint-prime-parts","kind":"fixed"} -->

### Rivens

- **The comparables drawer accounts for its sample** It reports how many asks are in the sample, how many carry a listing time, the newest-to-oldest span, and the seller-status counts; each auction says how long ago it was listed; and the DE band note says plainly that its number is a sold count. A single Refresh replaces keeping the first fetch for the life of the view. <!-- app-note {"id":"riven-comps-sample","kind":"improved"} -->

### Selling

- **A re-checked quote stops looking fresher than it is** A cached buyer read was stamped with the clock at the moment it was served instead of when the payload was decoded, so re-checking inside the cache window moved the check time forward while the data stayed the same. The displayed check time now reflects when the quote was actually observed. <!-- app-note {"id":"live-quote-observed-at","kind":"fixed"} -->

### Scanning

- **No more inventory-ready popup after every scan** The post-scan pass still rebuilds the tray and records its summary, but it no longer writes an inbox entry or fires a desktop notice that duplicated the daily sell digest. The retired notification category is gone from settings, and stored preferences and inbox rows are cleaned up when they are read. <!-- app-note {"id":"drop-scan-notification","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.7.105 - 2026-09-15

# 📋 TennoWorth Desktop 0.7.105

TennoWorth Desktop 0.7.105 turns Routines into a checklist you can actually keep.

Track the daily and weekly habits that compound, and add the monthly goals you are working toward - each with its own tick. Put them in the order you want with the buttons or by dragging, and the list remembers where you left it. This release also updates the TLS library the app uses for market connections.

## Changelog (5)

### Routines

- **Tick off what you have already done** Routines is a real checklist now: mark a daily or weekly task as you finish it, and the tick stays until that period resets. <!-- app-note {"id":"routine-checklist","kind":"improved"} -->
- **Keep a list of monthly goals** Add as many goals as you are genuinely working on, rename one in place, or remove it. Each goal carries its own tick, and the ticks reset with the month while the goals stay. <!-- app-note {"id":"monthly-goals","kind":"improved"} -->
- **Put the list in the order you want** Move a goal with the Up and Down buttons, or drag it by the handle to any position. The order is kept between sessions. <!-- app-note {"id":"goal-reordering","kind":"improved"} -->

### Scanning

- **Steadier inventory scanning** Capture rejects values that do not match the shape the game produces, keeps session details out of error messages, and bounds its own resource use. <!-- app-note {"id":"capture-hardening","kind":"fixed"} -->

### Security

- **Updated the library that secures market connections** TennoWorth now uses a rustls release that rejects TLS 1.3 handshake messages sent at the wrong encryption level. <!-- app-note {"id":"rustls-2026-0285","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.7.104 - 2026-09-11

# 🧭 TennoWorth Desktop 0.7.104

TennoWorth Desktop 0.7.104 makes inventory advice useful sooner and safer to act on.

See protected opportunities before connecting WFM, recover without losing sight of your last good scan, and review exactly what changed after an update. Daily installation counting remains off unless you choose to enable it.

## Changelog (5)

### Selling

- **Get protected estimates before connecting WFM** Scan or restore inventory to see estimated selling and ducat opportunities that honor your keep rules. The new What I’m keeping summary makes quantities and item rules easier to review. <!-- app-note {"id":"protected-estimates","kind":"improved"} -->
- **Post only from the inventory you reviewed** Listing changes and recovered batches now require the matching current game scan. If your inventory changed, TennoWorth keeps your edits and tells you whether to scan or recheck quantities. <!-- app-note {"id":"listing-scan-identity","kind":"fixed"} -->

### Recovery

- **Keep your last good inventory after a scan problem** Failed scans and scans with no tradeable items leave the last successful inventory visible with its real age. Retry, update, Settings, and reporting actions remain available. <!-- app-note {"id":"inventory-recovery","kind":"fixed"} -->

### Privacy

- **Choose whether to share a daily installation count** Sharing is off by default. If enabled in Settings, TennoWorth sends a rotating daily token without account, inventory, hardware, version, or activity details. <!-- app-note {"id":"daily-installation-count","kind":"improved"} -->

### Updates

- **Read what changed after an update** TennoWorth brings together the bundled notes for every release you skipped and lets you reopen them from Settings → Updates → What’s new. <!-- app-note {"id":"installed-update-notes","kind":"improved"} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.7.103 - 2026-09-08

# 🔧 TennoWorth Desktop 0.7.103

TennoWorth Desktop 0.7.103 fixes inventory scanning and update downloads.

Scan your inventory without game metadata blocking the result, and update directly from older supported versions without a cached download disappearing after another release.

## Changelog (2)

### Inventory

- **More reliable inventory scans** Fixed a scan error caused by game data that was not needed to read your inventory. <!-- app-note {"id":"scan-metadata","kind":"fixed"} -->

### Updates

- **Updates work when you have missed a release** Older update links keep working after a newer version comes out. <!-- app-note {"id":"update-downloads","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically. Downloads are available below.

## 0.7.102 - 2026-09-08

# 💱 TennoWorth Desktop 0.7.102

TennoWorth Desktop 0.7.102 is ready.

Plan sales around what you want to keep, compare complete sets with individual parts, and see how much of your stack visible buyers can cover.

## Changelog (4)

### Selling

- **Choose what you want to keep** Set aside copies or save the parts for a set you are building. Your selling and ducat suggestions take those choices into account. <!-- app-note {"id":"keep-plan","kind":"improved"} -->
- **Plan sales for complete sets** Add complete sets to Trade Session without counting their parts again in another sale. <!-- app-note {"id":"complete-sets","kind":"improved"} -->
- **Find buyers for larger stacks** See how much of your stack the listed buyers want, and compare their offers with your asking price. <!-- app-note {"id":"buyer-stacks","kind":"improved"} -->

### Reliability

- **Your latest inventory stays in view** An older calculation finishing late will no longer replace your newer scan, import, or plan. <!-- app-note {"id":"newest-inventory","kind":"fixed"} -->

## Updating

TennoWorth checks for updates automatically. Downloads are available below.

## 0.7.101 - 2026-09-08

# 🐧 TennoWorth Desktop 0.7.101

TennoWorth Desktop 0.7.101 is a small Linux hotfix.

Feedback forms and other external links now open your browser from the AppImage on systems affected by bundled library conflicts.

## Changelog (1)

### Linux

- **Links open your browser again** Report a bug, suggest an improvement, or open an item on warframe.market from the Linux AppImage. <!-- app-note {"id":"appimage-links","kind":"fixed","platforms":["linux"]} -->

## Updating

TennoWorth checks for updates automatically at launch and every 30 minutes while it is open. Downloads for Windows and Linux are available in the assets below.

## 0.7.1 - 2026-09-08

# 🎨 TennoWorth Desktop 0.7.1

TennoWorth Desktop 0.7.1 is ready.

This update makes Settings and the trading dashboard easier to scan, with consistent spacing, clearer labels, and more room for item names and actions. It also fixes the enlarged, blurred background pattern seen in WebKit.

## Changelog (6)

### Interface

- Align Settings and notification preferences in one column, with separate detection, reward-card, and diagnostics groups.
- Use consistent page headings, section spacing, and labelled controls across the trading and management views.
- Label Top picks facts and give item names, riven comparisons, and table actions enough room to remain readable.
- Separate watch creation from monitoring and ledger totals from listing automation and trade history.

### Fixes

- Keep the background grid and diagonal hatching sharp and evenly spaced on WebKit surfaces.

### Market data

- Refresh the bundled market snapshot and item catalog used when a live refresh is unavailable.

## Updating

TennoWorth checks for updates automatically. Downloads are available below.

## 0.7.0 - 2026-09-08

# 🎯 TennoWorth Desktop 0.7.0

TennoWorth Desktop 0.7.0 is ready.

Plan your next trading session, keep track of completed sales, and choose which market opportunities deserve an alert. This release brings Trade Session and a persistent notification inbox to Windows and Linux, alongside clearer layouts and safer listing review.

## Changelog (10)

### Trading

- Plan a Trade Session with Fast Cash, Plat per Trade, Clear Inventory, or Max Value, using a trade budget and optional platinum target.
- Review existing and proposed listings together, preserve edits during refresh, and recheck quantities, allowance, and changed orders before submission.
- Compare bulk orders using per-item prices and submit the reviewed lot total, with consistent pricing across live quotes and streamed price alerts.
- Protect global and per-item reserves in session planning and sell digests, and require a fresh scan before recommending items given away since the last scan.

### Notifications

- Keep completed trades, price-watch matches, Baro reminders, relevant calendar events, and daily sell opportunities in a persistent inbox.
- Select which notification categories are enabled and which may show desktop popups; preferences survive restarts.
- See listing follow-up when a completed sale needs attention, with replay protection that prevents duplicate trade handling.

### Desktop

- Use clearer light and dark layouts with responsive tables, readable long names, and review controls that remain reachable in narrow or short windows.
- Open bug reports and improvement suggestions from the app, and retain partially recognized relic rewards in their correct positions.

### Windows

- Run release and snapshot verification from Windows checkout paths, including paths containing spaces and URL-sensitive characters.

## Updating

TennoWorth checks for updates automatically. Use the in-app updater or download the Windows installer or Linux AppImage below.

Finish or discard pending Trade Session listing batches before downgrading; older versions do not understand their explicit lot sizes.

## 0.6.6 - 2026-09-03

- Relic reward recognition on Linux now follows the reward row's
  screen-height-scaled geometry and uses OCR-friendly grayscale crops, fixing
  reward screens that opened correctly but returned no recognized choices.
- Recognition now combines stable partial results across capture retries, so
  one temporarily unreadable reward slot no longer discards the other choices.

## 0.6.5 - 2026-08-30

- On Wayland, relic reward results now use a native layer-shell overlay that
  stays above borderless-fullscreen Warframe without taking focus or
  intercepting clicks. The existing desktop window remains available as a
  compatibility fallback.
- Overlay placement now maps XWayland capture geometry onto Wayland outputs,
  including mixed-DPI and fractional-scale layouts. Settings reports capture
  and presentation backends separately for clearer diagnostics.

## 0.6.4 - 2026-08-29

- TennoWorth now uses a cleaner transparent application icon with corrected
  honeycomb geometry.

## 0.6.3 - 2026-08-28

**Desktop recovery and account controls are more dependable.**

- Trade detection no longer guesses which warframe.market listing to adjust
  when EE.log omits a mod rank or item subtype, or when multiple listings share
  an item slug. Unambiguous untiered sales continue to reduce or close their
  matching listing automatically.
- Desktop event subscriptions now detach when panels, dialogs, update banners,
  or the relic overlay unmount, preventing duplicate notifications and progress
  updates after repeatedly opening those surfaces.
- The desktop market snapshot now refreshes after network reconnection and
  every 30 minutes, allowing offline launches to recover without an app restart.
- Settings now shows the warframe.market session state and provides a confirmed
  logout that removes saved credentials and interrupted listing batches from
  the device.

**Updates and inventory restores fail more safely.**

- Manual update checks now explain when a Linux install cannot self-update and
  needs the AppImage, instead of incorrectly reporting that install as current.
- Restoring an encrypted inventory backup now uses an in-app review step and
  cannot decrypt or replace a non-empty inventory before explicit confirmation.

**Small interface fixes round out the release.**

- Relic-overlay document styles are now isolated from the hosted site, restoring
  normal page scrolling while preserving the transparent overlay surface.
- GitHub and Ko-fi links are now available from the hosted status bar and the
  desktop sidebar.

## 0.6.2 - 2026-08-28

- Settings now includes a manual **Check for updates** action on Windows and
  Linux AppImage builds. TennoWorth also checks the signed updater manifest
  every 30 minutes while running; downloads and installation still require
  explicit confirmation.

## 0.6.1 - 2026-08-28

**Windows is now one installer, and the release carries one checksum file.**

- **The `.msi` is retired.** Every release shipped two Windows installers that
  did the same job; the NSIS `.exe` is the one the in-app updater uses, and it
  is the smaller of the two. Nothing is lost by dropping the other. If you
  installed from the MSI, you keep receiving updates - the updater falls back
  to the generic Windows entry on its own, and they arrive as the `.exe`
  installer.
- **Windows `.sha256` sidecars are gone.** `SHA256SUMS` on the release lists
  the same hash. Verify with `sha256sum --ignore-missing -c SHA256SUMS` - the
  `--ignore-missing` is what lets you check one downloaded file against a list
  naming all of them. The AppImage keeps its own `.sha256` sidecar, because it
  is also served unversioned from the rolling updater release.
- Together these take a release from twelve assets down to seven, of which two
  are the source archives GitHub attaches on its own.

**Relic reward recognition is available as an opt-in local overlay.**

- TennoWorth can watch `EE.log` for reward-screen timing, capture the Warframe
  window, recognize one to four English reward names locally with Tesseract,
  and place market and owned-count context over the choices. A manual
  `Ctrl+Shift+O` fallback is available when the log marker is missing or late.
- Recognition now reports capture, OCR, layout, and catalog-match failures
  separately. Uncertain matches may be shown, but are never marked as the best
  pick. Cached results appear first while optional live prices refresh.
- Optional diagnostics retain only the newest ten local runs and can include
  the captured reward area, name crops, OCR output, layout, results, and stage
  timings. Nothing is uploaded automatically, and diagnostics stay off by
  default because captures may contain player or game information.
- The initial supported capture paths are native window capture on Windows and
  X11, including XWayland sessions. Native Wayland capture and exclusive
  fullscreen are not supported yet.

**Inventory recommendations and desktop behavior are more accurate.**

- Set recipes preserve required duplicate components, fixing recommendations
  such as Kogake Prime needing two boots and two gauntlets. Set economics now
  distinguish current asks from instant-sale bids and explain the comparison.
- Desktop links open through the operating system with an HTTPS host allowlist.
- Riven cards no longer present unsupported values; comparisons are limited to
  the stat information supplied by the source data.
- The desktop workspace scrolls independently again without breaking the
  document-scrolling layout used on narrow screens.

## Unreleased

*Fold this into the next version's section when you run `release.ts prepare`.*

## 0.6.0 - 2026-08-22

**Linux is now distributed as an AppImage, and only as an AppImage.** If you
installed from the apt or dnf repository, or from the AUR, read this.

- **The `.deb` and `.rpm` builds are gone, and the two AUR packages are frozen
  at 0.5.0.** The AppImage is the only Linux build that can update itself -
  Tauri's updater never supported the others - so every Linux user was
  choosing between a package that goes stale silently and one that doesn't.
  One channel that works beats four that half-work.
- **Nothing you installed will break.** The apt and dnf repositories stay
  online and keep serving 0.5.0; the AUR packages still build 0.5.0. They
  simply stop receiving new versions. **To keep getting updates, download
  `TennoWorth-x86_64.AppImage` from this release** - it self-updates from
  then on.

  **Update, 2026-09-01:** the frozen apt and dnf archives have now been
  removed. Their original 0.5.0 package files remain attached to the GitHub
  release for archival use. The two AUR package names remain held by the
  project maintainer, but are still frozen and unsupported.
- **The memory-scan permission hint was wrong for AppImage users** and now
  isn't. `setcap` cannot work there: the AppImage runs from a temporary mount
  that ignores file capabilities, and the path changes every launch. The app
  now tells you to allow same-user ptrace instead, with the line to make it
  survive a reboot. It also no longer suggests a command the kernel refuses
  outright when `ptrace_scope` is 3.

## 0.5.0 - 2026-08-21

A visual overhaul: TennoWorth now has one theme in two modes, and the theme
control has moved somewhere sensible.

- **One theme, light and dark.** The paper-and-ink look is now the whole
  design - square corners, dotted rules, no glow, and an active state that
  inverts rather than changing colour. Its dark mode is new: a deep warm
  brown-black that keeps the same character with the lights off.
- **Corpus, Vitruvian and Baseline are gone.** Four half-finished looks made
  every screen a compromise; one look done properly is better. If you were on
  one of them, you'll land on the new theme automatically.
- **Theme selection moved to Settings → Appearance**, along with a new
  Settings view. Light, Dark, or System - System follows your OS and changes
  with it. It used to sit in the sidebar and on the landing page, which is not
  where a preference belongs.
- **The app is lighter.** Dropping the retired looks removed three token sets,
  their structural rules, and five bundled fonts.

## 0.4.0 - 2026-08-21

The app itself is unchanged since 0.3.8 - this release is about how releases
are built and how you can verify them.

- **Windows installers now ship `.sha256` files.** `SECURITY.md` has told you
  to check them for a while; until now they only existed for the Linux
  artifacts. The `.exe` and `.msi` both have one, in the same `sha256sum`
  format as everything else.
- **Every release carries a `SHA256SUMS`** listing all of its assets, so one
  `sha256sum -c SHA256SUMS` covers the lot.
- **Releases are now published in one step.** A release used to become public
  while parts of it were still uploading, and could go out with an asset
  missing. Now everything is built, verified and attached to a draft first,
  and made public once - so a release you can see is a release that is
  complete.
- **The verification instructions in `SECURITY.md` were corrected**, including
  a stale claim that builds were reproducible. They are publicly auditable CI
  builds; the docs now say so.
