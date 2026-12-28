<script lang="ts">
  import CopyButton from '../../ui/CopyButton.svelte';
  import { fitTable } from '../../ui/table-fit';
  import { LINUX_INSTALL_COMMAND } from './install-command';
  import { money, type DeskRow } from '../market/desk';

  let { rows = [] }: {
    /** Items the pipeline picked for a sample inventory, at real prices. */
    rows?: Array<DeskRow & { owned: number; potential: number | null }>;
  } = $props();

  // Two platforms, two tabs: Windows installer and Linux AppImage.
  type Os = 'windows' | 'linux';
  // Default the active tab to the visitor's OS so a Windows user lands on the
  // Windows block and a Linux user on the AppImage block without a click.
  let activeOs = $state<Os>(detectOs());
  const osOrder: Os[] = ['windows', 'linux'];
  let installOpen = $state(false);

  function detectOs(): Os {
    try {
      const p = (navigator.platform || '').toLowerCase();
      return p.includes('win') ? 'windows' : 'linux';
    } catch {
      return 'windows';
    }
  }
  function openInstall(os: Os): void {
    activeOs = os;
    installOpen = true;
  }

  const RELEASES = 'https://github.com/tennoworth/tennoworth/releases/latest';

  // Install blocks - keep the Linux command byte-identical to README.md's, so
  // the two can't drift (the Windows row points at the latest release instead
  // of a one-liner; the app auto-updates from there).
  const install = {
    linux: {
      title: 'Linux',
      note: 'One file, any distro, self-updating. First run: make it executable, then launch it like any app.',
      cmd: LINUX_INSTALL_COMMAND,
      copiable: true,
    },
    windows: {
      title: 'Windows',
      note: 'Download the .exe installer from the latest release. Unsigned, so SmartScreen warns - click More info → Run anyway. The app updates itself from there.',
      cmd: 'Download from the latest release - https://github.com/tennoworth/tennoworth/releases/latest',
      copiable: false,
    },
  } as const;

  const firstRun = [
    { n: '01', title: 'Install and launch', body: 'Open Warframe and get past the login screen - the credentials the scan needs are in memory by then.' },
    { n: '02', title: 'Scan inventory', body: 'Click Scan inventory in the app. It reads the running game’s memory and loads your items.' },
    { n: '03', title: 'See what to sell', body: 'Your ranked sell list is ready - filter by vaulted, ducats, presets, and your own price and quantity edits.' },
    { n: '04', title: 'List on warframe.market (optional)', body: 'Log in once in-app (token encrypted on your machine) to post listings and manage orders.' },
  ] as const;

  // The Linux ptrace grant lives on the scan step - it's the one thing that
  // trips a first-time Linux user up. Kept separate from the step body so the
  // code block renders as copyable, not inline prose. Only shown on the Linux
  // tab - it doesn't apply to Windows.
  //
  // File capabilities are ignored on the AppImage's nosuid FUSE mount, and
  // its temporary executable path changes on every launch. Yama is what
  // refuses the read on a default Debian/Ubuntu/Arch box (scope 1 allows
  // tracing descendants only, and the game is Steam's child, not ours). The
  // app itself prints the precise diagnosis - including the scope it found -
  // when a scan is refused; this is the common fix, stated once.
  const PTRACE_NOTE =
    'Linux: if the scan says “Permission denied”, reading the game’s memory needs ptrace. Allow it for this session (resets on reboot):';
  const PTRACE_CMD = 'sudo sysctl kernel.yama.ptrace_scope=0';
  const isLinux = $derived(activeOs === 'linux');

</script>

<section id="desktop" class="wrap tw pitch" aria-labelledby="desktop-title">
  <div class="rail"><h2 id="desktop-title">Desktop app</h2></div>
  <div class="halves">
    <div class="say">
      <h3>See which of these you already own.</h3>
      <p>The app reads your inventory on your own PC, ranks what to sell, and lists it on warframe.market when you say so.</p>
      <div class="get">
        <a class="btn primary lg" href={RELEASES} target="_blank" rel="noopener noreferrer">Download for Windows</a>
        <button type="button" class="btn lg" onclick={() => openInstall('linux')} aria-expanded={installOpen} aria-controls="desktop-install">Linux and Steam Deck</button>
      </div>
      <p>Free and open source. No Overwolf, no ads, no TennoWorth account.</p>
      <p><a href="#trust">Is this safe? Can I get banned?</a></p>
    </div>
    <div class="demo">
      {#if rows.length}
        <div class="scroll" {@attach fitTable}>
          <table class="tw sample">
            <thead><tr><th class="l">Item</th><th>You own</th><th data-drop="1">Price</th><th>Worth</th></tr></thead>
            <tbody>
              {#each rows as row (row.slug)}
                <tr><td class="l">{row.name}</td><td>{row.owned}</td><td class="price">{money(row.price)}</td><td class="price">{money(row.potential)}</td></tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
      <div class="line"><span class="exp">{#if rows.length}A sample inventory at real prices.{' '}{/if}The app also covers sets and spare parts, relics, rivens, price watches and a sales ledger. <a href="/desktop/">Look around the app</a></span></div>
    </div>
  </div>

  <details class="disc install" id="desktop-install" bind:open={installOpen}>
    <summary>
      <span class="lbl">Install &amp; verify</span>
      <span class="exp">Windows .exe · Linux AppImage · first run · how to check the build</span>
    </summary>
    <div class="disc-body">
      <div class="ui-segmented" role="tablist" aria-label="Operating system">
        {#each osOrder as key (key)}
          <button
            role="tab"
            id="tab-{key}"
            aria-controls="panel-install"
            aria-selected={activeOs === key}
            tabindex={activeOs === key ? 0 : -1}
            onclick={() => (activeOs = key)}
            onkeydown={(e) => {
              // Arrow-key navigation between tabs (WAI-ARIA tabs pattern).
              const idx = osOrder.indexOf(activeOs);
              let next = null;
              if (e.key === 'ArrowRight') next = osOrder[(idx + 1) % osOrder.length];
              if (e.key === 'ArrowLeft') next = osOrder[(idx - 1 + osOrder.length) % osOrder.length];
              if (next) {
                e.preventDefault();
                activeOs = next;
                document.getElementById(`tab-${next}`)?.focus();
              }
            }}
          >{install[key].title}</button>
        {/each}
      </div>
      <div role="tabpanel" id="panel-install" aria-labelledby="tab-{activeOs}">
        <div class="snippet-row">
          <pre class="snippet"><code>{install[activeOs].cmd}</code></pre>
          {#if install[activeOs].copiable}
            <CopyButton text={install[activeOs].cmd} />
          {:else}
            <a class="btn" href={RELEASES} target="_blank" rel="noopener noreferrer">Open latest release ↗</a>
          {/if}
        </div>
        <p class="note">{install[activeOs].note}</p>
      </div>

      <h4>First run</h4>
      <ol class="steps">
        {#each firstRun as s (s.n)}
          <li>
            <span class="n">{s.n}</span>
            <div class="sbody">
              <strong>{s.title}</strong>
              <p>{s.body}</p>
              {#if s.n === '02' && isLinux}
                <p class="note">{PTRACE_NOTE}</p>
                <div class="snippet-row inline">
                  <pre class="snippet"><code>{PTRACE_CMD}</code></pre>
                  <CopyButton text={PTRACE_CMD} />
                </div>
              {/if}
            </div>
          </li>
        {/each}
      </ol>

      <h4>Verify</h4>
      <p class="note">
        Every release from 0.10.112 on is built in public CI from the tagged commit and
        carries a signed SHA256SUMS list with a SHA256SUMS.minisig signature, so you
        can verify what you download before running it. Updates are signed: the app
        verifies each one against a key compiled into the running binary before installing it. The
        Windows build is <strong>unsigned</strong> - no paid certificate - so SmartScreen warns once;
        the app only ever reads the running game's memory, and your inventory stays on your machine. Full detail in
        <a href="https://github.com/tennoworth/tennoworth/blob/main/SECURITY.md" target="_blank" rel="noopener noreferrer">SECURITY.md</a>.
      </p>
    </div>
  </details>
</section>

<style>
  .pitch { scroll-margin-top: var(--s3); }
  .halves { display: grid; grid-template-columns: minmax(0, 5fr) minmax(0, 7fr); }
  .say { display: flex; flex-direction: column; align-items: flex-start; gap: var(--s3); padding: var(--s5) var(--s5) var(--s5) var(--inset); border-right: 1px solid var(--hairline); font-family: var(--font-body); }
  .say h3 { margin: 0; font: 600 var(--text-statement)/1.25 var(--font-body); letter-spacing: 0; text-transform: none; text-wrap: balance; color: var(--fg); }
  .say p { margin: 0; max-width: 44ch; font-size: var(--text-body); line-height: 1.5; color: var(--muted); }
  .get { display: flex; flex-wrap: wrap; gap: var(--s2); }
  .demo { display: flex; flex-direction: column; min-width: 0; }
  .demo .line { margin-top: auto; padding: var(--s2) var(--inset); border-top: 1px var(--rule) var(--hairline); font-size: var(--text-caption); }
  @media (max-width: 48rem) {
    .halves { grid-template-columns: minmax(0, 1fr); }
    .say { padding: var(--s4) var(--inset); border-right: 0; border-bottom: 1px solid var(--hairline); }
  }

  .disc { border-top: 1px solid var(--border); }
  .disc > summary {
    display: flex; align-items: center; gap: var(--s2);
    min-height: var(--rail); padding: 0 var(--inset);
    cursor: pointer; list-style: none; user-select: none;
    font-size: var(--text-caption); color: var(--muted); white-space: nowrap;
  }
  .disc > summary:hover { color: var(--fg); text-decoration: none; }
  .disc > summary .lbl { width: auto; color: var(--fg); }
  .disc-body { padding: var(--s3) var(--inset) var(--s4); border-top: 1px var(--rule) var(--hairline); display: flex; flex-direction: column; gap: var(--s3); }
  .disc-body .ui-segmented { align-self: flex-start; }
  .disc-body h4 { margin: var(--s2) 0 0; font-size: var(--text-caption); letter-spacing: 0.12em; text-transform: uppercase; color: var(--muted); font-weight: 600; }
  /* The summary's one-line exp must be allowed to ellipsize on narrow
     viewports rather than push the +/- marker off the rail. */
  .disc > summary .exp { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .snippet-row { display: flex; gap: var(--s2); align-items: stretch; }
  .snippet-row > :global(.copybtn) { min-height: var(--ctl-xs); }
  .snippet-row:not(.inline) > :global(.copybtn) { align-self: flex-start; }
  .snippet-row.inline { margin: var(--s2) 0 0; max-width: 34rem; }
  .snippet-row.inline .snippet { padding: var(--s1) var(--s2); font-size: var(--text-caption); white-space: nowrap; }
  .snippet {
    flex: 1; min-width: 0; overflow-x: auto; margin: 0;
    background: var(--panel-2); border: 1px solid var(--border); border-radius: var(--radius-input);
    padding: var(--s2) var(--s3);
    font-family: var(--font-mono); font-size: var(--text-caption); color: var(--fg); white-space: pre;
  }
  .snippet code { background: transparent; padding: 0; font-size: inherit; }
  .note { margin: 0; font-size: var(--text-caption); line-height: 1rem; color: var(--muted); max-width: 72ch; }
  .note a { color: var(--accent); }
  .note strong { color: var(--fg); }
  .steps { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: 1fr 1fr; gap: var(--s2) var(--s5); }
  .steps li { display: flex; gap: var(--s3); align-items: flex-start; }
  .steps .n { font-family: var(--font-mono); font-size: var(--text-caption); letter-spacing: 0.05em; color: var(--accent); font-weight: 600; min-width: 1.5rem; line-height: 1.25rem; }
  .sbody { min-width: 0; }
  .sbody strong { font-size: var(--text-control); font-weight: 600; line-height: 1.25rem; }
  .sbody p { margin: 0; font-size: var(--text-caption); line-height: 1rem; color: var(--muted); }
  @media (max-width: 720px) { .steps { grid-template-columns: 1fr; } }
</style>
