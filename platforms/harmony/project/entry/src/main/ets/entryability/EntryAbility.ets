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
  private immersive: boolean = false;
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
    AppStorage.setOrCreate('igmpForeground', false);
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

  private updateInsets = (): void => {
    const win = this.win;
    if (!win || !this.immersive || !this.visible) { return; }
    const scale = win.getUIContext().vp2px(1);
    if (!(scale > 0)) { return; }
    let left = 0, top = 0, right = 0, bottom = 0;
    // Window rectangles are physical pixels. The touch and layout space is vp.
    // A cutout may overlap the status bar, so never add their heights.
    for (const type of [window.AvoidAreaType.TYPE_SYSTEM, window.AvoidAreaType.TYPE_CUTOUT,
      window.AvoidAreaType.TYPE_NAVIGATION_INDICATOR]) {
      try {
        const area = win.getWindowAvoidArea(type);
        left = Math.max(left, area.leftRect.width);
        top = Math.max(top, area.topRect.height);
        right = Math.max(right, area.rightRect.width);
        bottom = Math.max(bottom, area.bottomRect.height);
      } catch (_) { continue; }
    }
    player.insets(left / scale, top / scale, right / scale, bottom / scale);
    AppStorage.setOrCreate('igmpFrame', ++this.generation);
  };

  private async load(stage: window.WindowStage): Promise<void> {
    let win: window.Window;
    try { win = stage.getMainWindowSync(); }
    catch (_) { console.error('IGMP window unavailable'); return; }
    this.win = win;
    let fullscreen = false;
    try {
      await win.setWindowLayoutFullScreen(true);
      if (this.win !== win) { return; }
      fullscreen = true;
      await win.setWindowSystemBarProperties({
        statusBarColor: '#00000000', navigationBarColor: '#00000000',
        statusBarContentColor: '#FFFFFF', navigationBarContentColor: '#FFFFFF'
      });
    } catch (_) { console.warn('IGMP default window layout'); }
    if (this.win !== win) { return; }
    try {
      await stage.loadContent('pages/Index');
      if (this.win !== win) { return; }
    } catch (_) { console.error('IGMP page unavailable'); return; }
    if (!fullscreen) { player.insets(0, 0, 0, 0); return; }
    this.immersive = true;
    try {
      win.on('avoidAreaChange', this.updateInsets);
      win.on('windowSizeChange', this.updateInsets);
      win.setWindowBackgroundColor('#162634');
    } catch (_) { console.warn('IGMP window events unavailable'); }
    this.updateInsets();
  }
  onForeground(): void {
    this.visible = true;
    player.command(7);
    this.updateInsets();
    AppStorage.setOrCreate('igmpForeground', true);
    this.update();
  }
  onBackground(): void {
    this.visible = false;
    AppStorage.setOrCreate('igmpForeground', false);
    player.command(6);
    this.keepAwake(false);
  }
  onWindowStageDestroy(): void {
    this.dim = false;
    this.immersive = false;
    const win = this.win;
    this.win = undefined;
    try {
      win?.off('avoidAreaChange', this.updateInsets);
      win?.off('windowSizeChange', this.updateInsets);
    } catch (_) { console.warn('IGMP window already closed'); }
  }
  onDestroy(): void {
    this.visible = false;
    AppStorage.setOrCreate('igmpForeground', false);
    AppStorage.setOrCreate('igmpPlaying', false);
    player.command(4);
    this.media?.close();
    this.media = undefined;
  }
}
