import { FrameCallback } from '@ohos.arkui.UIContext';
import { common } from '@kit.AbilityKit';
import player from 'libigmp_harmony.so';

class Frame extends FrameCallback {
  private draw: () => void;
  constructor(draw: () => void) { super(); this.draw = draw; }
  onFrame(_time: number): void { this.draw(); }
}

class CanvasController extends XComponentController {
  private activeId: string = '';
  ready: (id: string) => void = () => {};
  resized: (rect: SurfaceRect) => void = () => {};
  onSurfaceCreated(id: string): void { this.activeId = id; this.ready(id); }
  onSurfaceChanged(id: string, rect: SurfaceRect): void {
    if (id === this.activeId) { this.resized(rect); }
  }
  onSurfaceDestroyed(id: string): void {
    if (id === this.activeId) { this.activeId = ''; this.ready(''); }
  }
}

@Entry
@Component
struct Index {
  @StorageProp('igmpBoot') boot: number = 0;
  @StorageProp('igmpFrame') @Watch('request') update: number = 0;
  @StorageProp('igmpForeground') @Watch('syncDisplay') foreground: boolean = false;
  @State message: string = '';
  private canvas: CanvasController = new CanvasController();
  private widthPx: number = 0;
  private heightPx: number = 0;
  private surfaceId: string = '';
  private timer: number = -1;
  private retries: number = 0;
  private current: number = -1;
  private epoch: number = 0;
  private visible: boolean = true;
  private connected: boolean = false;
  private waiting: boolean = false;

  aboutToAppear(): void {
    this.canvas.ready = (id: string) => {
      this.detach();
      this.surfaceId = id;
      if (id) { this.connect(); }
    };
    this.canvas.resized = (rect: SurfaceRect) => this.resize(rect);
  }
  private connect(): void {
    if (!this.surfaceId || !this.visible || !this.foreground) { return; }
    this.connected = false;
    if (player.surface(this.surfaceId) < 0) {
      this.message = '连接屏幕失败，点此重试 · Retry';
      return;
    }
    this.connected = true;
    this.resize(this.canvas.getXComponentSurfaceRect());
  }
  private resize(rect: SurfaceRect): void {
    this.widthPx = Math.round(rect.surfaceWidth);
    this.heightPx = Math.round(rect.surfaceHeight);
    this.retries = 0;
    this.message = '';
    this.request();
  }
  private disconnect(): void {
    clearTimeout(this.timer);
    this.epoch++;
    this.waiting = false;
    if (this.current >= 0) {
      player.touch(3, 0, 0);
      this.current = -1;
    }
    if (this.connected) {
      this.connected = false;
      player.surface('');
    }
  }
  private syncDisplay(): void {
    if (!this.visible || !this.foreground) { this.disconnect(); }
    else if (!this.connected) { this.connect(); }
  }
  private detach(): void {
    this.disconnect();
    this.surfaceId = '';
  }
  aboutToDisappear(): void { this.detach(); }
  onPageShow(): void { this.visible = true; this.syncDisplay(); }
  onPageHide(): void { this.visible = false; this.syncDisplay(); }
  onBackPress(): boolean {
    const used = player.command(8) !== 0;
    this.request();
    if (used) { return true; }
    if (AppStorage.get<boolean>('igmpPlaying')) {
      const ctx = this.getUIContext().getHostContext() as common.UIAbilityContext;
      if (ctx) {
        ctx.moveAbilityToBackground().catch(() => {
          this.getUIContext().getPromptAction().showToast({message: '请使用主屏幕手势 · Swipe home'});
        });
        return true;
      }
    }
    return false;
  }
  private send(e: TouchEvent): void {
    if (!this.connected) { return; }
    if (e.type === TouchType.Cancel) {
      if (this.current >= 0) { player.touch(3, 0, 0); }
      this.current = -1;
      this.request();
      return;
    }
    for (const t of e.changedTouches) {
      if (e.type === TouchType.Down && this.current < 0) { this.current = t.id; }
      if (t.id !== this.current) { continue; }
      const kind = e.type === TouchType.Down ? 0 : (e.type === TouchType.Up ? 2 : 1);
      player.touch(kind, t.x, t.y);
      if (kind === 2) { this.current = -1; }
      this.request();
      break;
    }
  }
  private request(): void {
    if (!this.connected || this.waiting || this.widthPx < 1 || this.heightPx < 1 ||
      this.message.length || this.boot !== 0) { return; }
    clearTimeout(this.timer);
    this.waiting = true;
    const epoch = this.epoch;
    this.getUIContext().postFrameCallback(new Frame(() => {
      if (this.epoch !== epoch) { return; }
      this.waiting = false;
      if (!this.connected || this.widthPx < 1 || this.heightPx < 1) { return; }
      const result = player.render(this.widthPx, this.heightPx, this.getUIContext().vp2px(1));
      if (result === 2 && ++this.retries <= 30) { this.request(); return; }
      if (result < 0 || result === 2) {
        this.message = '屏幕暂不可用，点此重试 · Retry';
        return;
      }
      this.retries = 0;
      const delay = player.delay();
      if (delay > 0) { this.timer = setTimeout(() => this.request(), delay); }
    }));
  }

  build() {
    Stack() {
      if (this.boot === 0 && this.foreground) {
        XComponent({id: 'igmp', type: XComponentType.TEXTURE, controller: this.canvas})
          .width('100%').height('100%').renderFit(RenderFit.TOP_LEFT).backgroundColor('#162634')
          .onTouch((event: TouchEvent) => this.send(event))
      }
      if (this.message || this.boot !== 0) {
        Text(this.message || ('播放器启动失败 · Startup error ' + this.boot))
          .fontColor('#ffe3a0').padding(18).backgroundColor('#162634').onClick(() => this.connect())
      }
    }.width('100%').height('100%').backgroundColor('#162634')
  }
}
