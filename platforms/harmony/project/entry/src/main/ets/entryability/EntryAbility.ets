import { UIAbility } from '@kit.AbilityKit';
import { window } from '@kit.ArkUI';
import { i18n } from '@kit.LocalizationKit';
import player from 'libigmp_harmony.so';
import { Session, Track } from './Session';
import { chooseFiles } from './Imports';

interface Action {
  kind: string;
  value: string;
}

export default class EntryAbility extends UIAbility {
  private win?: window.Window;
  private media?: Session;
  private zh: boolean = true;
  private visible: boolean = false;
  private dim: boolean = false;
  private choosing: boolean = false;
  private generation: number = 0;
  private screenUpdates: Promise<void> = Promise.resolve();

  onCreate(): void {
    this.zh = i18n.System.getSystemLanguage().startsWith('zh');
    this.media = new Session(this.context, (s: string) => this.notice(s));
    const result = player.setup(this.context.filesDir, this.context.resourceManager,
      this.zh, () => this.update());
    AppStorage.setOrCreate('igmpBoot', result);
    AppStorage.setOrCreate('igmpFrame', 0);
    AppStorage.setOrCreate('igmpPlaying', false);
    if (result === 0) { this.update(); }
  }

  private notice(message: string): void {
    if (!this.visible || !message) { return; }
    try {
      this.win?.getUIContext().getPromptAction().showToast({message: message, duration: 3000});
    } catch (_) { console.warn('IGMP window unavailable'); }
  }

  private async importFiles(path: string): Promise<void> {
    if (this.choosing || !this.visible) { return; }
    this.choosing = true;
    try {
      this.notice(await chooseFiles(this.context, path, this.zh));
    } catch (_) {
      this.notice(this.zh ? '未导入文件，请重新选择' : 'No files imported. Try again.');
    } finally { this.choosing = false; }
  }

  private keepAwake(on: boolean): void {
    const win = this.win;
    if (!win || this.dim === on) { return; }
    this.dim = on;
    this.screenUpdates = this.screenUpdates.then(async () => {
      const enable = on && this.visible;
      await win.setWindowKeepScreenOn(enable);
      await win.setWindowBrightness(enable ? 0.01 : -1);
    }).catch(() => {
      this.notice(this.zh ? '无法更改屏幕状态' : 'Could not update the display');
    });
  }

  private update(): void {
    const events = JSON.parse(player.events()) as Action[];
    for (const event of events) {
      if (event.kind === 'media') {
        const track = JSON.parse(event.value) as Track;
        this.zh = track.zh;
        AppStorage.setOrCreate('igmpPlaying', track.phase === 'playing' || track.phase === 'gap');
        this.media?.update(track);
      } else if (event.kind === 'open' && event.value.startsWith('https://') && this.visible) {
        this.context.openLink(event.value).catch(() => {
          this.notice(this.zh ? '无法打开链接' : 'Could not open link');
        });
      } else if (event.kind === 'import') {
        this.importFiles(event.value);
      } else if (event.kind === 'dim') {
        this.keepAwake(event.value === '1');
      }
    }
    if (this.visible) { AppStorage.setOrCreate('igmpFrame', ++this.generation); }
  }

  onWindowStageCreate(stage: window.WindowStage): void {
    this.load(stage);
  }

  private async load(stage: window.WindowStage): Promise<void> {
    try {
      this.win = stage.getMainWindowSync();
      await this.win.setWindowLayoutFullScreen(false);
    } catch (_) { console.warn('IGMP default window layout'); }
    try { await stage.loadContent('pages/Index'); }
    catch (_) { console.error('IGMP page unavailable'); }
  }
  onForeground(): void {
    this.visible = true;
    player.command(7);
    this.update();
  }
  onBackground(): void {
    this.visible = false;
    player.command(6);
    this.keepAwake(false);
  }
  onWindowStageDestroy(): void { this.dim = false; this.win = undefined; }
  onDestroy(): void {
    this.visible = false;
    AppStorage.setOrCreate('igmpPlaying', false);
    player.command(4);
    this.media?.close();
    this.media = undefined;
  }
}
