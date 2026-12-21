<script lang="ts">
  import { useDesktopServices } from '../shell/desktop-context';
  const { desktopWfmLogin, desktopWfmLoginCancel, desktopWfmLoginWithToken, desktopWfmUnlock } = useDesktopServices();
  import { humanError } from '../../contracts/errors';
  import WfmTokenGuide from './WfmTokenGuide.svelte';
  import Select from '../../ui/Select.svelte';
  import { busy } from '../../ui/keyboard-actions';

  import { t } from '../../i18n/i18n.svelte';

  const PLATFORMS = ['pc', 'ps4', 'xbox', 'switch'] as const;
  let platformOptions = $derived(PLATFORMS.map(value => ({ value, label: t(`auth.platform.${value}`) })));
  
import { DesktopCmdError } from '../../contracts/errors';

  let { onunlocked, onautherror, onreport, gaming = false, platform = null }: {
    onunlocked: (next: string | null) => void;
    /** A sign-in or unlock failure worth a bug report; cleared on success. */
    onautherror?: (error: unknown) => void;
    onreport?: () => void;
    /** The controller layout, where Steam Gaming Mode usually has no password store. */
    gaming?: boolean;
    /** From `health`: each system has one password store to name. */
    platform?: string | null;
  } = $props();

  let wfmLoginDialog = $state<HTMLDialogElement>();
  // Shown only when the saved sign-in could not be opened; a working one opens
  // with nothing on screen.
  let wfmUnlockDialog = $state<HTMLDialogElement>();
  let wfmLoginPlatform = $state('pc');
  // 'token' is the fallback for when the sign-in window cannot work (its page
  // crashes on Linux when GStreamer lacks an audio sink): the user signs in with their
  // own browser and pastes its JWT cookie.
  let wfmLoginMode = $state<'window' | 'token'>('window');
  let wfmLoginSubmit = $state<HTMLButtonElement>();
  let wfmUnlockSubmit = $state<HTMLButtonElement>();
  let wfmLoginToken = $state('');
  let wfmAuthBusy = $state(false);
  let wfmAuthError = $state<string | null>(null);
  // A password store that did not answer gets plain words; the system's own
  // text stays one click away for a bug report.
  let wfmKeyringDetail = $state<string | null>(null);
  // A closed window or a keyring that did not answer is the user's to fix, not a bug.
  let wfmAuthReportable = $state(false);
  // What to do once the session unlocks: 'list' re-opens the listing flow the
  // CTA started; null (the Resume path) leaves the caller where it was. Threaded
  // to onunlocked; DesktopShell owns what 'list' means.
  let authNext: string | null = null;

  function failed(err: unknown) {
    const code = err instanceof DesktopCmdError ? err.code : null;
    const keyring = code === 'keyring_unavailable' || code === 'key_file_unreadable';
    wfmAuthError = code === 'key_file_unreadable' ? t('auth.keyFile')
      : !keyring ? humanError(err)
      : gaming ? t('auth.keyringGaming')
      : t(platform === 'windows' ? 'auth.keyringWindows' : 'auth.keyring');
    wfmKeyringDetail = keyring ? humanError(err) : null;
    wfmAuthReportable = !keyring;
    if (wfmAuthReportable) onautherror?.(err);
  }

  export async function open(code: string, next: string | null = null) {
    wfmAuthError = null;
    wfmKeyringDetail = null;
    wfmAuthReportable = false;
    authNext = next;
    // A press during a quiet attempt waits for it rather than being dropped,
    // and asks only if the saved sign-in still did not open.
    if (quiet) {
      const { outcome, err } = await quiet;
      if (outcome === 'unlocked' && code === 'needs_unlock') return;
      if (outcome === 'needs_login') code = 'needs_login';
      else if (outcome === 'failed' && code === 'needs_unlock') {
        // Its Try again is the retry.
        failed(err);
        showUnlockDialog();
        return;
      }
    }
    if (code === 'needs_login') {
      wfmLoginDialog?.showModal();
      // The dialog would focus its first control, so on a controller A would
      // change the platform instead of starting the sign-in.
      if (wfmLoginMode === 'window') wfmLoginSubmit?.focus();
    } else {
      await performWfmUnlock();
    }
  }

  type QuietOutcome = 'unlocked' | 'needs_login' | 'failed';
  // The error travels with the outcome, so a press that waited can show it
  // at once instead of running the unlock again.
  let quiet: Promise<{ outcome: QuietOutcome; err?: unknown }> | null = null;
  /** Opens the saved sign-in with no dialog, whatever the outcome: for a
   *  surface the pad steps through, where a dialog would hold the pad. The
   *  surface shows its own Unlock and Sign in when it did not open. */
  export function tryUnlock(): Promise<QuietOutcome> {
    if (quiet) return quiet.then((r) => r.outcome);
    if (wfmAuthBusy) return Promise.resolve('failed');
    // A press that joins this attempt sets its own next step meanwhile.
    authNext = null;
    wfmAuthBusy = true;
    const attempt = (async (): Promise<{ outcome: QuietOutcome; err?: unknown }> => {
      try {
        await desktopWfmUnlock();
        unlocked();
        return { outcome: 'unlocked' };
      } catch (err) {
        return { outcome: err instanceof DesktopCmdError && err.code === 'needs_login' ? 'needs_login' : 'failed', err };
      } finally {
        wfmAuthBusy = false;
        quiet = null;
      }
    })();
    quiet = attempt;
    return attempt.then((r) => r.outcome);
  }

  function unlocked() {
    onautherror?.(null);
    onunlocked(authNext);
    authNext = null;
  }

  function goToLogin() {
    wfmUnlockDialog?.close();
    open('needs_login', authNext);
  }

  async function performWfmLogin(e: SubmitEvent) {
    e?.preventDefault();
    if (wfmAuthBusy) return;
    wfmAuthError = null;
    wfmKeyringDetail = null;
    wfmAuthReportable = false;
    wfmAuthBusy = true;
    try {
      if (wfmLoginMode === 'token') {
        await desktopWfmLoginWithToken(wfmLoginToken, wfmLoginPlatform);
      } else {
        await desktopWfmLogin(wfmLoginPlatform);
      }
      wfmLoginDialog?.close();
      unlocked();
    } catch (err) {
      const code = err instanceof DesktopCmdError ? err.code : null;
      if (code === 'signin_window_failed') {
        wfmLoginMode = 'token';
        failed(err);
      } else if (code !== 'cancelled') {
        failed(err);
      } else if (wfmLoginDialog?.open) {
        // Closing the WFM window is a choice, not a failure; the Cancel path
        // has already closed this dialog.
        wfmAuthError = t('auth.windowClosed');
      }
    } finally {
      wfmLoginToken = '';
      wfmAuthBusy = false;
    }
  }

  function cancelWfmLogin() {
    wfmLoginDialog?.close();
    if (wfmAuthBusy) {
      desktopWfmLoginCancel().catch((e) => console.error('closing the sign-in window failed', e));
    }
  }

  function showUnlockDialog() {
    if (wfmUnlockDialog?.open) return;
    wfmUnlockDialog?.showModal();
    // Not the first control, the details disclosure: Try again is the step.
    wfmUnlockSubmit?.focus();
  }

  // Opens the saved sign-in with the key this device kept. Only a failure puts
  // anything on screen: a sign-in that can no longer open goes straight to the
  // sign-in dialog, anything else (a keyring that did not answer, a network
  // failure) to a dialog that can retry.
  async function performWfmUnlock(e?: SubmitEvent) {
    e?.preventDefault();
    if (wfmAuthBusy) return;
    wfmAuthError = null;
    wfmKeyringDetail = null;
    wfmAuthReportable = false;
    wfmAuthBusy = true;
    try {
      await desktopWfmUnlock();
      wfmUnlockDialog?.close();
      unlocked();
    } catch (err) {
      if (err instanceof DesktopCmdError && err.code === 'needs_login') {
        wfmUnlockDialog?.close();
        open('needs_login', authNext);
      } else {
        failed(err);
        showUnlockDialog();
      }
    } finally {
      wfmAuthBusy = false;
    }
  }
</script>

<dialog bind:this={wfmLoginDialog} class="cryptobox" data-testid="wfm-login-dialog" oncancel={cancelWfmLogin}>
  <form onsubmit={performWfmLogin}>
    <header>
      <h3>{t('auth.loginTitle')}</h3>
      <p class="muted">
        {t(wfmLoginMode === 'token' ? 'auth.tokenLede' : 'auth.loginLede')}
      </p>
    </header>
    {#if wfmLoginMode === 'token'}
      <label>
        {t('auth.sessionToken')}
        <input
          type="password"
          autocomplete="off"
          spellcheck="false"
          data-testid="wfm-login-token"
          bind:value={wfmLoginToken}
          required
        />
      </label>
      <WfmTokenGuide />
    {/if}
    <div class="field">
      <span>{t('auth.platform')}</span>
      <Select label={t('auth.platform')} value={wfmLoginPlatform} options={platformOptions} onchange={(next) => (wfmLoginPlatform = next)} />
    </div>
    <!-- The fallback comes after the first step, not before it. -->
    {#if wfmLoginMode === 'token'}
      <p class="fallback muted">
        <button type="button" class="forgot" onclick={() => (wfmLoginMode = 'window')}>{t('auth.useWindow')}</button>
      </p>
    {:else}
      <p class="fallback muted">
        {t('auth.windowBroken')}
        <button type="button" class="forgot" data-testid="wfm-login-use-token" onclick={() => (wfmLoginMode = 'token')}>{t('auth.pasteToken')}</button>
        {t('auth.fromBrowser')}
      </p>
    {/if}
    {#if wfmAuthBusy && wfmLoginMode === 'window'}
      <p class="muted" role="status" data-testid="wfm-login-waiting">
        {t('auth.waiting')}
      </p>
    {/if}
    {#if wfmAuthError}
      <div class="err" id="wfm-login-error" role="alert" data-testid="wfm-auth-error">
        {wfmAuthError}
        {#if wfmAuthReportable && onreport}
          <p class="forgot-row"><button type="button" class="forgot" onclick={onreport}>{t('auth.report')}</button>{t('auth.reportAfter')}</p>
        {/if}
      </div>
    {/if}
    <footer>
      <button type="button" class="btn ghost" onclick={cancelWfmLogin}>{t('auth.cancel')}</button>
      <button type="submit" class="btn primary" {@attach busy(() => wfmAuthBusy)} bind:this={wfmLoginSubmit}>
        {#if wfmLoginMode === 'token'}
          {t(wfmAuthBusy ? 'auth.checkingToken' : 'auth.saveToken')}
        {:else}
          {t(wfmAuthBusy ? 'auth.waitingSignIn' : 'auth.continue')}
        {/if}
      </button>
    </footer>
  </form>
</dialog>

<dialog bind:this={wfmUnlockDialog} class="cryptobox" data-testid="wfm-unlock-dialog">
  <form onsubmit={performWfmUnlock}>
    <header>
      <h3>{t('auth.unlockTitle')}</h3>
      <p class="muted">
        {t('auth.unlockLede')}
      </p>
    </header>
    {#if wfmAuthError}
      <div class="err" id="wfm-unlock-error" role="alert" data-testid="wfm-auth-error">
        {wfmAuthError}
        {#if wfmKeyringDetail}
          <details class="detail"><summary>{t('auth.details')}</summary><p>{wfmKeyringDetail}</p></details>
        {/if}
        {#if wfmAuthReportable && onreport}
          <p class="forgot-row"><button type="button" class="forgot" onclick={onreport}>{t('auth.report')}</button>{t('auth.reportAfter')}</p>
        {/if}
      </div>
    {/if}
    <footer>
      <button type="button" class="btn ghost" onclick={() => wfmUnlockDialog?.close()}>{t('auth.cancel')}</button>
      <button type="button" class="btn" onclick={goToLogin}>{t('auth.loginAgain')}</button>
      <button type="submit" class="btn primary" {@attach busy(() => wfmAuthBusy)} bind:this={wfmUnlockSubmit}>{t(wfmAuthBusy ? 'auth.unlocking' : 'auth.retry')}</button>
    </footer>
  </form>
</dialog>

<style>
  /* The dialog.cryptobox shell lives in app.css, shared with ExportImportDialogs. */
  .forgot-row { display: flex; align-items: baseline; gap: var(--s1); margin: 0; }
  /* One sentence with a link inside it, so it wraps as text. */
  .fallback { margin: 0; }
  .detail { margin-top: var(--s2); }
  .detail > summary { cursor: pointer; }
  .detail > p { margin: var(--s1) 0 0; font-family: var(--font-mono); font-size: var(--text-caption); overflow-wrap: anywhere; }
  .forgot {
    background: none;
    border: none;
    padding: 0;
    font: inherit;
    font-size: inherit;
    color: var(--accent);
    text-decoration: underline;
    cursor: pointer;
  }
  .forgot:hover { color: var(--fg); }
</style>
