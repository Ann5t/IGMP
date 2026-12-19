import { common, wantAgent, WantAgent } from '@kit.AbilityKit';
import { avSession } from '@kit.AVSessionKit';
import { backgroundTaskManager } from '@kit.BackgroundTasksKit';
import player from 'libigmp_harmony.so';

export interface Track {
  phase: string;
  title: string;
  artist: string;
  zh: boolean;
}

// Serialize session and continuous-task changes. A delayed start must never
// undo a subsequent pause, switch or exit.
export class Session {
  private ctx: common.UIAbilityContext;
  private session?: avSession.AVSession;
  private launch?: WantAgent;
  private active: boolean = false;
  private running: boolean = false;
  private queued?: Track;
  private busy: boolean = false;
  private disposed: boolean = false;
  private warn: (message: string) => void;
  private warned: boolean = false;

  constructor(ctx: common.UIAbilityContext, warn: (message: string) => void) {
    this.ctx = ctx;
    this.warn = warn;
  }

  update(track: Track): void {
    if (this.disposed) { return; }
    this.queued = track;
    this.pump();
  }

  close(): void {
    this.disposed = true;
    this.queued = undefined;
    this.pump();
  }

  private async startSession(): Promise<void> {
    try {
      if (!this.launch) {
        this.launch = await wantAgent.getWantAgent({
          wants: [{bundleName: this.ctx.abilityInfo.bundleName, abilityName: this.ctx.abilityInfo.name}],
          actionType: wantAgent.OperationType.START_ABILITY, requestCode: 21,
          wantAgentFlags: [wantAgent.WantAgentFlags.UPDATE_PRESENT_FLAG]
        });
      }
      if (!this.session) {
        const s = await avSession.createAVSession(this.ctx, 'IGMP', 'audio');
        try {
          s.on('play', () => { player.command(1); });
          s.on('pause', () => { player.command(2); });
          s.on('playNext', () => { player.command(3); });
          s.on('stop', () => { player.command(4); });
          await s.setLaunchAbility(this.launch);
          this.session = s;
        } catch (e) {
          try { await s.destroy(); } catch (_) { console.warn('IGMP AVSession cleanup'); }
          throw e as Error;
        }
      }
      if (!this.active) {
        await this.session.activate();
        this.active = true;
      }
    } catch (error) {
      console.warn('IGMP startSession failed');
      throw error as Error;
    }
  }

  private async stopTask(): Promise<void> {
    try {
      if (this.running) {
        await backgroundTaskManager.stopBackgroundRunning(this.ctx);
        this.running = false;
      }
    } catch (error) {
      console.warn('IGMP stopTask failed');
      throw error as Error;
    }
  }

  private async apply(track: Track): Promise<void> {
    try {
      const playing = track.phase === 'playing' || track.phase === 'gap';
      if (!playing) { await this.stopTask(); }
      if (track.phase === 'idle') {
        if (this.session && this.active) {
          await this.session.setAVPlaybackState({state: avSession.PlaybackState.PLAYBACK_STATE_STOP});
          await this.session.deactivate();
          this.active = false;
        }
        return;
      }
      await this.startSession();
      const s = this.session;
      if (!s || this.disposed) { return; }
      await s.setAVMetadata({assetId: 'igmp-live', title: track.title, artist: track.artist});
      const state = playing ? avSession.PlaybackState.PLAYBACK_STATE_PLAY :
        (track.phase === 'loading' ? avSession.PlaybackState.PLAYBACK_STATE_PREPARE :
        avSession.PlaybackState.PLAYBACK_STATE_PAUSE);
      await s.setAVPlaybackState({state: state});
      if (playing && !this.running && this.launch && !this.queued && !this.disposed) {
        await backgroundTaskManager.startBackgroundRunning(this.ctx,
          backgroundTaskManager.BackgroundMode.AUDIO_PLAYBACK, this.launch);
        this.running = true;
      }
    } catch (error) {
      console.warn('IGMP apply failed');
      throw error as Error;
    }
  }

  private async pump(): Promise<void> {
    if (this.busy) { return; }
    this.busy = true;
    try {
      while (this.queued && !this.disposed) {
        const current = this.queued;
        this.queued = undefined;
        try {
          await this.apply(current);
          this.warned = false;
        } catch (_) {
          if (!this.warned && !this.disposed) {
            this.warn(current.zh ? '系统媒体控制暂不可用，切到后台可能暂停' :
              'Media controls unavailable. Playback may pause in the background.');
          }
          this.warned = true;
        }
      }
      if (this.disposed) {
        try { await this.stopTask(); } catch (_) { console.warn('IGMP task already stopped'); }
        try { await this.session?.destroy(); } catch (_) { console.warn('IGMP session closed'); }
        this.session = undefined;
      }
    } finally {
      this.busy = false;
    }
  }
}
