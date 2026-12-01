/**
 * Desktop application updates, seen from the webview.
 *
 * The shell owns one instance so the update banner and Settings → Updates read
 * and drive the same check, download and restart. Two independent copies once
 * let Settings find an update that only the banner, at the top of the page,
 * could install.
 *
 * Contract with the Rust side is in adapters/desktop-update.ts: a check reports
 * how it ended in `outcome` rather than rejecting, and only `install()` downloads anything. It runs on
 * a click, or by itself only when the user turned automatic updates on.
 */
import type { DesktopServices } from '../../contracts/services';
import { UPDATE_CHECK_INTERVAL_MS, type LinuxRequirement, type UpdateProgress, type UpdateStatus } from '../../contracts/update';
import { humanError } from '../../contracts/errors';
import type { SettingsStore } from '../../contracts/state-store';

export type UpdateServices = Pick<
  DesktopServices,
  'updateStatus' | 'checkUpdate' | 'installUpdate' | 'restartApp' | 'onUpdateAvailable' | 'onUpdateProgress'
>;

/** What the progress bar draws: bytes so far and the speed over the last few seconds. */
export interface DownloadProgress extends UpdateProgress {
  /** Bytes per second, or null until two reports are far enough apart to say. */
  rate: number | null;
}

// Long enough to smooth one stalled chunk, short enough to follow a real
// change in speed.
const RATE_WINDOW_MS = 3000;

export const LATEST_RELEASE_URL = 'https://github.com/tennoworth/tennoworth/releases/latest';

export class UpdateController {
  info = $state<UpdateStatus | null>(null);
  /** Read at start, unlike `info`, which waits for an update or a check. */
  linuxRequirement = $state<LinuxRequirement | null>(null);
  checking = $state(false);
  installing = $state(false);
  installed = $state(false);
  error = $state<string | null>(null);
  /**
   * The download's signature did not match the key this install trusts. Only a
   * manual install can cross that, so the UI says so instead of showing the
   * updater's raw error - which is all a user saw when the signing key was
   * replaced in 2026-09.
   */
  needsManualInstall = $state(false);
  /** The banner was closed; a newly offered update or an explicit check reopens it. */
  dismissed = $state(false);
  /** A check was asked for from a surface that reports through the banner. */
  announced = $state(false);
  /** Download and install an offered update without waiting for a click. Off unless the user chose it. */
  automatic = $state(false);
  /** The running download, while `installing`; null before the first report. */
  progress = $state<DownloadProgress | null>(null);
  #samples: Array<{ at: number; bytes: number }> = [];
  /** Whether this install can save the automatic choice (the desktop shell's store). */
  readonly canAutomate: boolean;
  // On Windows the installer closes the app, so an automatic install waits
  // out a listing review or trade session rather than throwing it away.
  #held = false;
  // One automatic attempt per offered version: a failed download is reported
  // once, not retried every periodic check.
  #attempted: string | null = null;

  constructor(private services: UpdateServices, private store?: SettingsStore) {
    this.canAutomate = store !== undefined;
    this.automatic = store?.getSetting('auto-update') === 'on';
  }

  async setAutomatic(on: boolean): Promise<void> {
    if (!this.store) return;
    this.automatic = on;
    await this.store.setSetting('auto-update', on ? 'on' : 'off');
    this.#installAutomatically();
  }

  /** Pause automatic installs while the user is in the middle of something. */
  hold(held: boolean): void {
    this.#held = held;
    this.#installAutomatically();
  }

  /** Listen for launch pushes, read the stored status, and keep checking. Returns a disposer. */
  start(): () => void {
    // Best-effort throughout: a failure here must never disturb boot, and
    // "no update" needs no UI at all.
    const unlisten = this.services.onUpdateAvailable((s) => this.offer(s));
    const unlistenProgress = this.services.onUpdateProgress((p) => this.report(p));
    void this.services.updateStatus().then(
      (s) => {
        this.linuxRequirement = s.linux_requirement ?? null;
        if (s.available && !this.info?.available) this.info = s;
        this.#installAutomatically();
      },
      (e) => console.error('update status read failed', e),
    );
    const timer = window.setInterval(() => {
      if (this.checking || this.installing || this.installed) return;
      void this.services.checkUpdate().then(
        (s) => this.offer(s),
        (e) => console.error('periodic update check failed', e),
      );
    }, UPDATE_CHECK_INTERVAL_MS);
    return () => {
      window.clearInterval(timer);
      unlisten();
      unlistenProgress();
    };
  }

  /**
   * Fetch the manifest now. Nothing is downloaded. `announce` is for callers
   * with no status of their own, so the banner reports even "up to date".
   */
  async check({ announce = false } = {}): Promise<void> {
    if (announce) {
      this.announced = true;
      this.dismissed = false;
    }
    if (this.checking || this.installing || this.installed) return;
    this.checking = true;
    this.error = null;
    try {
      this.info = await this.services.checkUpdate();
    } catch (error) {
      this.error = humanError(error);
    } finally {
      this.checking = false;
    }
    this.#installAutomatically();
  }

  // The only download path: a click, or the user's automatic-updates choice.
  // install_update rejects on a download
  // failure or a bad bundle signature, which is shown while the running app
  // stays intact (and the update stays retryable).
  async install(): Promise<void> {
    if (this.installing || this.installed || !this.info?.available) return;
    this.error = null;
    this.needsManualInstall = false;
    this.installing = true;
    this.progress = null;
    this.#samples = [];
    try {
      await this.services.installUpdate();
      this.installed = true;
    } catch (e) {
      const message = humanError(e);
      if (/signature/i.test(message)) this.needsManualInstall = true;
      else this.error = message;
    } finally {
      this.installing = false;
      this.progress = null;
    }
  }

  /** A progress report from the download. `now` is for tests. */
  report(p: UpdateProgress, now = Date.now()): void {
    if (!this.installing) return;
    this.#samples.push({ at: now, bytes: p.downloaded });
    while (this.#samples.length > 2 && now - this.#samples[1].at >= RATE_WINDOW_MS) this.#samples.shift();
    const first = this.#samples[0];
    const span = now - first.at;
    this.progress = { ...p, rate: span >= 250 ? ((p.downloaded - first.bytes) * 1000) / span : null };
  }

  async restart(): Promise<void> {
    this.error = null;
    try {
      await this.services.restartApp();
    } catch (e) {
      this.error = humanError(e);
    }
  }

  private offer(s: UpdateStatus): void {
    // A failed background check stays quiet: an update it kept was already offered.
    if (!s.available || s.outcome !== 'ok' || this.installing || this.installed) return;
    this.info = s;
    this.dismissed = false;
    this.#installAutomatically();
  }

  #installAutomatically(): void {
    const version = this.info?.available ? this.info.version ?? '' : null;
    if (!this.automatic || this.#held || version === null || this.#attempted === version) return;
    if (this.checking || this.installing || this.installed) return;
    this.#attempted = version;
    void this.install();
  }
}
