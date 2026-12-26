import { asError, humanError } from '../contracts/errors';
import { LATEST_RELEASE_URL, UPDATE_CHECK_INTERVAL_MS, type UpdateStatus } from '../contracts/update';
import { carryFailedPage } from '../domain/failed-start';
import { resolveInvoke } from './runtime';

const REPORT_URL = 'https://github.com/tennoworth/tennoworth/issues/new?template=bug-report.yml';

const setting = (key: string) => resolveInvoke()<string | null>('get_setting', { key });

interface Failure {
  /** The page is being closed or reloaded, which can cut its loads short. */
  leaving: () => boolean;
  report: () => void;
  reload?: () => void;
}

const LEAVE_MS = 300;

/** Mark the page this start failed on, so the next start opens Sell instead.
 *  A start cut off by a quit or a reload did not fail. */
async function rememberFailedPage({ leaving, report }: Failure): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, LEAVE_MS));
  if (leaving()) return;
  report();
  try {
    const view = await setting('view');
    if (!view || view === 'sell') return;
    carryFailedPage(view);
    await resolveInvoke()('set_setting', { key: 'failed-start', value: view });
  } catch (error) {
    console.error(error);
  }
}

function add<K extends keyof HTMLElementTagNameMap>(parent: HTMLElement, tag: K, text = ''): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  element.textContent = text;
  parent.append(element);
  return element;
}

function addButton(parent: HTMLElement, text: string, press: () => void, look = 'btn'): HTMLButtonElement {
  const button = add(parent, 'button', text);
  button.type = 'button';
  button.className = look;
  button.addEventListener('click', press);
  return button;
}

function addAddress(parent: HTMLElement, text: string, url: string): void {
  add(parent, 'p', text);
  const address = add(parent, 'code', url);
  address.style.userSelect = 'text';
  address.style.setProperty('-webkit-user-select', 'text');
}

/** The update in this page's own words. Downloads on a click, or by itself when
 *  the player turned automatic updates on. On Windows the installer then closes
 *  and reopens the app; elsewhere it restarts only on a click. */
function offerUpdate(parent: HTMLElement, fallback: HTMLElement): () => void {
  const closes = /Windows/.test(navigator.userAgent) ? ' TennoWorth closes to install it, then opens again.' : '';
  const status = add(parent, 'p');
  status.setAttribute('role', 'status');
  let version: string | null = null;
  let attempted: string | null = null;
  let state: 'waiting' | 'installing' | 'installed' = 'waiting';
  const button = addButton(parent, 'Install update', () => void (state === 'installed' ? restart() : install()));
  button.hidden = true;

  async function restart(): Promise<void> {
    try {
      await resolveInvoke()('restart_app');
    } catch (error) {
      status.textContent = `TennoWorth could not restart itself: ${humanError(asError(error)).replace(/\.$/, '')}. Quit it and open it again.`;
    }
  }

  async function install(): Promise<void> {
    if (state !== 'waiting' || version === null) return;
    const wanted = version;
    state = 'installing';
    button.setAttribute('aria-disabled', 'true');
    button.textContent = 'Installing…';
    status.textContent = `Downloading and installing version ${wanted}. This can take a few minutes.${closes}`;
    try {
      await resolveInvoke()('install_update');
      state = 'installed';
      button.textContent = 'Restart now';
      status.textContent = `Version ${wanted} is installed. Restart TennoWorth to use it.`;
    } catch (error) {
      const reason = humanError(asError(error)).replace(/(\. Try again)?\.$/, '');
      state = 'waiting';
      button.textContent = 'Install update';
      status.textContent = /signature/i.test(reason)
        ? `This copy of TennoWorth cannot install version ${wanted} itself. Install it by hand from the download address below.`
        : `${reason}. Try again, or install it by hand from the download address below.`;
    } finally {
      button.removeAttribute('aria-disabled');
    }
  }

  async function offer(update: UpdateStatus): Promise<void> {
    if (state !== 'waiting') return;
    if (!update.available) {
      // Only a check that worked can say the update is gone.
      if (update.outcome !== 'ok' || version === null) return;
      version = null;
      status.textContent = '';
      if (document.activeElement === button) fallback.focus();
      button.hidden = true;
      return;
    }
    if (update.version !== version) {
      version = update.version ?? '';
      status.textContent = `Version ${version} is available and may fix this. You have version ${update.current_version}.${closes}`;
      button.hidden = false;
    }
    if (attempted === version || (await setting('auto-update')) !== 'on') return;
    attempted = version;
    await install();
  }

  const ask = (command: 'update_status' | 'check_update') =>
    Promise.resolve().then(() => resolveInvoke()<UpdateStatus>(command)).then(offer).catch((error: unknown) => console.error(error));
  void ask('update_status').then(() => ask('check_update'));
  const timer = window.setInterval(() => void ask('check_update'), UPDATE_CHECK_INTERVAL_MS);
  return () => window.clearInterval(timer);
}

const SAVE_LIMIT_MS = 1500;

/** Shown when the app could not start, so it needs no Svelte, WASM, text
 *  catalog or stylesheet, and still reads right when the app cannot be reached.
 *  Always in English, as no catalog may have loaded. Returns its cleanup. */
export function showStartupFailure(target: HTMLElement, failure: Failure): () => void {
  const remembered = rememberFailedPage(failure);
  const page = document.createElement('main');
  page.lang = 'en';
  page.dataset.testid = 'startup-failure';
  // The window is see-through on Linux, so the page needs its own ground.
  Object.assign(page.style, {
    boxSizing: 'border-box', minHeight: '100dvh', padding: '2rem', overflowWrap: 'anywhere',
    background: 'var(--bg, Canvas)', color: 'var(--fg, CanvasText)', font: '1rem/1.5 var(--font-body, system-ui)',
  });
  add(page, 'h1', 'TennoWorth could not start');
  add(page, 'p', 'Part of the app did not load. Try again. If that does not help, quit TennoWorth from its tray icon or end it in your system’s task manager, then open it again.')
    .setAttribute('role', 'alert');
  const retry = addButton(page, 'Try again', () => {
    void Promise.race([remembered, new Promise((resolve) => setTimeout(resolve, SAVE_LIMIT_MS))]).then(failure.reload ?? (() => location.reload()));
  }, 'btn primary');
  const stop = offerUpdate(page, retry);
  addAddress(page, 'To install the newest version by hand, copy this address into your browser. Your data stays:', LATEST_RELEASE_URL);
  addAddress(page, 'If it keeps happening, copy this address into your browser to report it:', REPORT_URL);
  target.replaceChildren(page);
  retry.focus();
  return stop;
}
