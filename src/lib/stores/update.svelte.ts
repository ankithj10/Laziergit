// Checking GitHub for a newer release and installing it (Settings > Updates).
import { t } from '../i18n';
import { errorMessage, ipc, type UpdateInfo } from '../ipc';
import { confirmDialog } from './confirm.svelte';

class UpdateStore {
  info = $state<UpdateInfo | null>(null);
  checking = $state(false);
  installing = $state(false);
  error = $state<string | null>(null);
  /** Set by the palette action so Settings opens on the Updates section. */
  reveal = false;

  async check() {
    if (this.checking || this.installing) return;
    this.checking = true;
    this.error = null;
    this.info = null;
    try {
      this.info = await ipc.checkUpdate();
    } catch (e) {
      this.error = errorMessage(e);
    } finally {
      this.checking = false;
    }
  }

  async install() {
    const version = this.info?.available && this.info.can_install ? this.info.latest : null;
    if (!version || this.installing) return;
    const ok = await confirmDialog.ask(t('update.confirm.title', { version }), t('update.confirm.body'), { confirmLabel: t('update.confirm') });
    if (!ok) return;
    this.installing = true;
    this.error = null;
    try {
      await ipc.installUpdate(version);
      // The app is exiting; the buttons stay disabled until it does.
    } catch (e) {
      this.error = errorMessage(e);
      this.installing = false;
    }
  }

  async openReleases() {
    try {
      await ipc.openReleasesPage();
    } catch (e) {
      this.error = errorMessage(e);
    }
  }
}

export const update = new UpdateStore();
