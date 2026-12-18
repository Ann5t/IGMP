package dev.igmp;

import android.app.*;
import android.content.*;
import android.media.*;
import android.media.session.*;
import android.os.*;
import java.io.File;
import java.util.Locale;

public class Playback extends Service {
  static {
    System.loadLibrary("igmp_core");
  }
  static native boolean downloadsEnabled();
  static native void prepare(String path,int rules);
  static native int progress();
  static native void lifecycle(String root, int kind, long value);
  private static native String choose();
  static volatile int rules=108; static volatile int world;
  private boolean lab;
  private boolean remix;
  private static native int game(String path,int code);
  private static native short[] gameBlock();
  private static native String gameName();
  private short[] block;
  private int offset;
  private final Runnable pump = this::pumpGame;
  private void pumpGame(){
    if(!active || !remix || voice==null || state!=7)return;
    try {
      if(block==null){
        block=gameBlock();offset=0;
        if(block==null){Main.gameStatus(-1);fail(8);return;}
        String name=gameName();
        if(name!=null&&!name.equals(trackName)){
          trackName=name;Main.track(name);
          event(33,0);
        }
      }
      int wrote=voice.write(block,offset,block.length-offset,AudioTrack.WRITE_NON_BLOCKING);
      if(wrote<0){fail(8);return;}
      offset+=wrote;
      if(offset==block.length)block=null;
      control.postDelayed(pump,wrote==0?45:30);
    } catch(RuntimeException err){fail(8);}
  }
  private AudioTrack streamGame(){
    int bytes=Math.max(24000,AudioTrack.getMinBufferSize(24000,AudioFormat.CHANNEL_OUT_MONO,AudioFormat.ENCODING_PCM_16BIT));
    AudioTrack track=new AudioTrack.Builder().setAudioAttributes(attrs)
        .setAudioFormat(new AudioFormat.Builder().setSampleRate(24000)
        .setEncoding(AudioFormat.ENCODING_PCM_16BIT).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
        .setBufferSizeInBytes(bytes).setTransferMode(AudioTrack.MODE_STREAM).build();
    if(track.getState()!=AudioTrack.STATE_INITIALIZED){track.release();throw new IllegalStateException();}
    return track;
  }
  static volatile int musicPercent=100;
  private float trackGain=1f;
  private boolean resumeOnGain;
  private MediaPlayer file;
  private static native int init(String path, long gap);
  private static native long dispatch(int cmd, long now, long value);
  private static native short[] samples(int track);
  private static volatile int state = 0;
  private static volatile long due;
  private static volatile boolean quick;
  static int phase() {
    return state;
  }
  static boolean fast() {
    return quick;
  }
  static volatile String trackName = "";
  private void render() {
    if (active && !lab) world=(int)event(26,0);
    Main.refresh(state, quick ? 1 : 0,world);
  }
  static volatile boolean zh = Locale.getDefault().getLanguage().equals("zh");
  private final HandlerThread thread = new HandlerThread("igmp-control");
  private Handler control;
  private MediaSession session;
  private AudioManager manager;
  private AudioTrack voice;
  static volatile boolean nature = true;
  private final AudioTrack[] effects = new AudioTrack[4];
  private int rainKind;
  private static native float[] rainRelease(int kind,int switching);
  private VolumeShaper rainShape;
  private AudioTrack endingRain;
  private final Runnable releaseRain = () -> {
    if (endingRain != null) {
      endingRain.release();
      endingRain = null;
      if (this.active) event(32,0);
    }
  };
  private void clearTail() {
    control.removeCallbacks(releaseRain);
    releaseRain.run();
  }
  private void endRain(boolean switching) {
    if (effects[0] == null) return;
    clearTail();
    int old = rainKind;
    endingRain = effects[0];
    effects[0] = null;
    rainKind = 0;
    event(30,0);
    try {
      float[] points = rainRelease(old, switching ? 1 : 0);
      int ms = (int)points[0];
      float[] gain = java.util.Arrays.copyOfRange(points,1,points.length);
      float[] times = new float[gain.length];
      for(int i=0;i<times.length;i++) times[i]=i/(float)(times.length-1);
      VolumeShaper.Configuration shape = new VolumeShaper.Configuration.Builder()
          .setInterpolatorType(VolumeShaper.Configuration.INTERPOLATOR_TYPE_LINEAR)
          .setDuration(ms).setCurve(times,gain).build();
      // Join at the actual current level, including a transition during attack.
      rainShape.replace(shape,VolumeShaper.Operation.PLAY,true);
      event(31,ms);
      control.postDelayed(releaseRain,ms+200L);
    } catch (RuntimeException unavailable) {
      clearTail();
      event(29,old);
    }
    rainShape = null;
  }
  private final Runnable natureTick = this::updateNature;
  private void releaseEffect(int index) {
    if (effects[index] != null) {
      effects[index].release();
      effects[index] = null;
    }
    if (index == 0) { rainKind = 0; rainShape = null; }
  }
  private void stopNature() {
    clearTail();
    control.removeCallbacks(natureTick);
    for (int i=0;i<effects.length;i++) releaseEffect(i);
  }
  private static VolumeShaper fadeIn(VolumeAutomation audio,int duration) {
    VolumeShaper shaper = audio.createVolumeShaper(new VolumeShaper.Configuration.Builder()
        .setDuration(duration).setCurve(new float[]{0f,0.5f,1f},new float[]{0f,0.5f,1f})
        .build());
    shaper.apply(VolumeShaper.Operation.PLAY);
    return shaper;
  }
  private void effect(int slot,int kind) {
    releaseEffect(slot);
    try {
      short[] pcm = samples(kind);
      if (pcm == null || pcm.length == 0) throw new IllegalStateException();
      boolean stereo = kind >= 14;
      AudioFormat format = new AudioFormat.Builder().setSampleRate(24000)
          .setChannelMask(stereo ? AudioFormat.CHANNEL_OUT_STEREO : AudioFormat.CHANNEL_OUT_MONO)
          .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build();
      AudioTrack track = new AudioTrack.Builder().setAudioAttributes(attrs)
          .setAudioFormat(format).setTransferMode(AudioTrack.MODE_STATIC)
          .setBufferSizeInBytes(pcm.length*2).build();
      effects[slot] = track;
      if (track.write(pcm,0,pcm.length)!=pcm.length) throw new IllegalStateException();
      if (slot==0) {
        if (track.setLoopPoints(0,pcm.length,-1)!=AudioTrack.SUCCESS)
          throw new IllegalStateException();
        rainKind=kind;
      } else {
        control.postDelayed(() -> {
          if (effects[slot]==track) releaseEffect(slot);
        },pcm.length/(stereo ? 48L : 24L)+180);
      }
      if (slot==0) rainShape=fadeIn(track,850);
      track.play();
    } catch (RuntimeException badEffect) {
      releaseEffect(slot);
      event(29,kind);
    }
  }
  private void updateNature() {
    control.removeCallbacks(natureTick);
    if (!active || remix || lab || state==4) {
      stopNature();
      return;
    }
    long start=now();
    if (!nature) {
      stopNature();
      long wait=event(46,0);
      if (wait>0) {
        render();
        control.postDelayed(natureTick,Math.max(1,wait-(now()-start)));
      }
      return;
    }
    long plan=event(27,0);
    if (plan<=0) {
      stopNature();
      return;
    }
    int rain=(int)(plan&15);
    if (rain!=rainKind) {
      endRain(rain!=0);
      if (rain!=0) effect(0,rain);
    }
    // Reserve slot zero for the rain bed. At most three independent one-shots.
    for (int i=0;i<15;i++) {
      if ((plan & (16L<<i))==0) continue;
      for (int slot=1;slot<effects.length;slot++) {
        if (effects[slot]==null) {
          effect(slot,14+i);
          break;
        }
      }
    }
    render();
    control.postDelayed(natureTick,Math.max(1,(plan>>20)-(now()-start)));
  }
  private AudioFocusRequest focus;
  private PowerManager.WakeLock lock;
  private long generation;
  private boolean active, first;
  private int epoch;
  private Runnable pending;
  private AlarmManager.OnAlarmListener alarm;

  // Handler time excludes deep sleep. Use an elapsed-time listener as a second
  // signal, never a wake lock or synthetic sound across the interlude.
  private void cancelDeadline() {
    if (pending != null) {
      control.removeCallbacks(pending);
      pending = null;
    }
    if (alarm != null) {
      getSystemService(AlarmManager.class).cancel(alarm);
      alarm = null;
    }
  }
  private void schedule(int token, long delay) {
    pending = () -> {
      if (token == epoch)
        apply(event(5, now() - due));
    };
    control.postDelayed(pending, delay);
    if (delay < 5000)
      return;
    alarm = pending::run;
    try {
      getSystemService(AlarmManager.class)
          .setExact(AlarmManager.ELAPSED_REALTIME_WAKEUP, due, "IGMP transition", alarm, control);
    } catch (SecurityException | IllegalArgumentException unavailable) {
      alarm = null;
      event(21, delay);
    }
  }
  private long started;
  private final AudioAttributes attrs = new AudioAttributes.Builder()
                                            .setUsage(AudioAttributes.USAGE_MEDIA)
                                            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                                            .build();
  private static long now() {
    return SystemClock.elapsedRealtime();
  }
  static String label(boolean zh) {
    int s = state;
    if (s == 7 && trackName.startsWith("S10 "))return "S10";
    if (s == 7) return zh ? "本地音乐" : "Local music";
    if (s == 3)
      return zh ? "音乐间歇" : "Interlude";
    String[] labels = zh ? new String[] {"待机", "原创试听", "第二首 · 晨光",
                               "", "已暂停", "测试完成", "播放错误"}
                         : new String[] {"Ready", "Demo", "02 · Dawn", "",
                               "Paused", "Complete", "Output error"};
    return labels[s];
  }
  private final BroadcastReceiver events = new BroadcastReceiver() {
    public void onReceive(Context c, Intent i) {
      String a = i.getAction();
      control.post(() -> {
        if (!active)
          return;
        if (AudioManager.ACTION_AUDIO_BECOMING_NOISY.equals(a)) {
          event(14, 0);
          command("pause", 0);
        } else
          event(13, Intent.ACTION_SCREEN_ON.equals(a) ? 1 : 0);
      });
    }
  };
  @Override
  public void onCreate() {
    super.onCreate();
    thread.start();
    control = new Handler(thread.getLooper());
    manager = getSystemService(AudioManager.class);
    lock = getSystemService(PowerManager.class)
               .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "IGMP:phrase");
    lock.setReferenceCounted(false);
    focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(attrs)
                .setOnAudioFocusChangeListener(
                    change
                    -> {
                      if (!active)
                        return;
                      event(10, change);
                      if (change==AudioManager.AUDIOFOCUS_GAIN && resumeOnGain) {
                        resumeOnGain=false;
                        if (state==4) command("play",0);
                      } else if (change==AudioManager.AUDIOFOCUS_LOSS) {
                        command("pause",0);
                      } else if (change<0 && state!=4) {
                        resumeOnGain=true;
                        apply(event(2,0));
                      }
                    },
                    control)
                .build();
    session = new MediaSession(this, "IGMP");
    session.setCallback(new MediaSession.Callback() {
      public void onPlay() {
        command("play", 1200000);
      }
      public void onPause() {
        command("pause", 0);
      }
      public void onSkipToNext() {
        command("next", 0);
      }
      public void onStop() {
        command("stop", 0);
      }
    }, control);
    session.setActive(true);
    IntentFilter f = new IntentFilter(Intent.ACTION_SCREEN_OFF);
    f.addAction(Intent.ACTION_SCREEN_ON);
    f.addAction(AudioManager.ACTION_AUDIO_BECOMING_NOISY);
    if (Build.VERSION.SDK_INT >= 33)
      registerReceiver(events, f, RECEIVER_NOT_EXPORTED);
    else
      registerReceiver(events, f);
    getSystemService(NotificationManager.class)
        .createNotificationChannel(
            new NotificationChannel("media", "IGMP", NotificationManager.IMPORTANCE_LOW));
  }
  private PendingIntent intent(String action) {
    return PendingIntent.getService(
        this, 0, new Intent(this, Playback.class).setAction(action), PendingIntent.FLAG_IMMUTABLE);
  }
  private Notification notification() {
    boolean pause = state == 4;
    return new Notification.Builder(this, "media")
        .setSmallIcon(android.R.drawable.ic_media_play)
        .setContentTitle("IGMP")
        .setContentText(label(zh))
        .setStyle(new Notification.MediaStyle()
                .setMediaSession(session.getSessionToken())
                .setShowActionsInCompactView(0, 1))
        .setContentIntent(PendingIntent.getActivity(
            this, 0, new Intent(this, Main.class), PendingIntent.FLAG_IMMUTABLE))
        .addAction(new Notification.Action
                .Builder(android.graphics.drawable.Icon.createWithResource(this,
                             pause ? android.R.drawable.ic_media_play
                                   : android.R.drawable.ic_media_pause),
                    pause ? (zh?"继续":"Play") : (zh?"暂停":"Pause"), intent(pause ? "play" : "pause"))
                .build())
        .addAction(new Notification.Action
                .Builder(android.graphics.drawable.Icon.createWithResource(
                             this, android.R.drawable.ic_media_next),
                    zh?"下一首":"Next", intent("next"))
                .build())
        .addAction(new Notification.Action
                .Builder(android.graphics.drawable.Icon.createWithResource(
                             this, android.R.drawable.ic_delete),
                    zh?"停止":"Stop", intent("stop"))
                .build())
        .build();
  }
  private void publish() {
    updateNature();
    render();
    int ps = state == 4 ? PlaybackState.STATE_PAUSED : PlaybackState.STATE_PLAYING;
    session.setPlaybackState(new PlaybackState.Builder()
            .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE
                | PlaybackState.ACTION_PLAY_PAUSE | PlaybackState.ACTION_SKIP_TO_NEXT
                | PlaybackState.ACTION_STOP)
            .setState(ps, PlaybackState.PLAYBACK_POSITION_UNKNOWN, state == 4 ? 0 : 1)
            .build());
    session.setMetadata(new MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE,
                state == 3 ? (zh ? "音乐间歇" : "Interlude") : label(zh))
            .putString(MediaMetadata.METADATA_KEY_ARTIST, "IGMP")
            .build());
    getSystemService(NotificationManager.class).notify(71, notification());
  }
  private long event(int cmd, long val) {
    return dispatch(cmd, now(), val);
  }
  private void unlock() {
    if (lock.isHeld())
      lock.release();
  }
  private void releaseVoice() {
    control.removeCallbacks(pump);block=null;
    if (file != null) {
      file.release();
      file = null;
    }
    if (voice != null) {
      voice.release();
      voice = null;
    }
    unlock();
  }
  private void finish(int end) {
    resumeOnGain=false;
    stopNature();
    epoch++;
    cancelDeadline();
    releaseVoice();
    manager.abandonAudioFocusRequest(focus);
    if (active)
      event(9, end);
    active = false;
    game("",0);remix=false;
    state = end;
    render();
    session.setActive(false);
    stopForeground(STOP_FOREGROUND_REMOVE);
    stopSelf();
  }
  private void fail(int reason) {
    if (active)
      event(7, reason);
    finish(6);
  }
  private void check(int token) {
    if (token != epoch || voice == null)
      return;
    int head = voice.getPlaybackHeadPosition();
    if (head > 0 && !first) {
      first = true;
      event(6, state);
      if (due > 0) {
        event(12, now() - due);
        due = 0;
      }
    }
    if (head >= voice.getBufferSizeInFrames()) {
      event(19, voice.getUnderrunCount());
      releaseVoice();
      complete();
      return;
    }
    if (now() - started > 12000) {
      fail(4);
      return;
    }
    control.postDelayed(() -> check(token), first ? 80 : 15);
  }
  private void complete() {
    if (!lab) event(23,rules);
    apply(event(4,generation));
  }
  private void apply(long result) {
    cancelDeadline();
    int token = ++epoch;
    if (result == -100) {
      fail(9);
      return;
    }
    if (result == -3) {
      finish(5);
      return;
    }
    if (result == -4) {
      control.removeCallbacks(pump);
      if (file != null) file.pause();
      if (voice != null)
        voice.pause();
      unlock();
      state = 4;
      if (!resumeOnGain) manager.abandonAudioFocusRequest(focus);
      publish();
      return;
    }
    if (result >= 0) {
      // Pausing a gap relinquishes focus. publish() may immediately start rain.
      if (state == 4 && manager.requestAudioFocus(focus)
              != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
        fail(1);
        return;
      }
      releaseVoice();
      state = 3;
      due = now() + result;
      event(8, due);
      publish();
      schedule(token, result);
      return;
    }
    if (result != -1 && result != -2) {
      finish(0);
      return;
    }
    try {
      if (manager.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
        fail(1);
        return;
      }
      state = (int) -result;
      if(remix){
        if(voice==null)voice=streamGame();
        voice.setVolume(musicPercent/100f);
        lock.acquire();
        state=7;
        voice.play();
        control.removeCallbacks(pump);pumpGame();
        if(active)publish();
        return;
      }
      if (file != null) {
        state = 7;
        file.start();
        publish();
        return;
      }
      lock.acquire(15000);
      if (voice == null) {
        generation = event(20, 0);
        first = false;
        if (!lab) event(23,rules);
        event(11, state);
        String path = lab ? null : choose();
        if (path != null) {
          MediaPlayer player = new MediaPlayer();
          file = player;
          player.setAudioAttributes(attrs);
          player.setWakeMode(this,PowerManager.PARTIAL_WAKE_LOCK);
          player.setOnCompletionListener(done -> {
            if (done != file) return;
            releaseVoice();
            complete();
          });
          player.setOnErrorListener((bad,what,extra) -> {
            if (bad == file) fail(8);
            return true;
          });
          player.setDataSource(path);
          player.prepare();
          trackGain=event(24,0)/1000f;
          float gain=trackGain*musicPercent/100f;
          player.setVolume(gain,gain);
          trackName = new java.io.File(path).getName();
          Main.track(trackName);
          state = 7;
          fadeIn(player,320);
          player.start();
          event(25,1);
          if (due > 0) {
            event(12,now()-due);
            due = 0;
          }
          unlock();
          publish();
          return;
        }
        event(25,0);
        short[] data = samples(lab ? state : 1 + (int)((generation-1)%2));
        if (data == null) {
          fail(2);
          return;
        }
        AudioFormat format = new AudioFormat.Builder()
                                 .setSampleRate(48000)
                                 .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                                 .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                                 .build();
        voice = new AudioTrack.Builder()
                    .setAudioAttributes(attrs)
                    .setAudioFormat(format)
                    .setTransferMode(AudioTrack.MODE_STATIC)
                    .setBufferSizeInBytes(data.length * 2)
                    .build();
        if (voice.write(data, 0, data.length) != data.length) {
          fail(3);
          return;
        }
      }
      started = now();
      voice.play();
      publish();
      check(token);
    } catch (RuntimeException | java.io.IOException e) {
      fail(5);
    }
  }
  private void command(String cmd, long gap) {
    if (cmd == null || cmd.equals("stop")) {
      finish(0);
      return;
    }
    if (resumeOnGain && (cmd.equals("pause") || cmd.equals("next") || cmd.equals("play") || cmd.equals("lab"))) {
      resumeOnGain=false;
      manager.abandonAudioFocusRequest(focus);
    }
    // Ignore stale media commands delivered after stop or service recreation.
    if (!active && (cmd.equals("pause") || cmd.equals("next"))) {
      finish(0);
      return;
    }
    if (cmd.equals("language")) {
      if (!active) {finish(0);return;}
      publish();
      return;
    }
    if (cmd.equals("volume")) {
      if (!active) {finish(0);return;}
      if(remix && voice!=null)voice.setVolume(musicPercent/100f);
      if (file!=null) {
        float gain=trackGain*musicPercent/100f;
        file.setVolume(gain,gain);
      }
      return;
    }
    if (cmd.equals("nature")) {
      if (!active) {finish(0);return;}
      event(28,nature?1:0);
      updateNature();
      return;
    }
    boolean change=cmd.equals("remix")||cmd.equals("world");
    android.content.SharedPreferences prefs=getSharedPreferences("scenes",0);
    if(change || (!active && cmd.equals("play") && prefs.getBoolean("remix",false))){
      boolean target=!cmd.equals("world");
      AudioTrack pending=null;
      try{
        if(target){
          pending=streamGame();
          if(game(new File(getExternalFilesDir(null),"s10").getPath(),1)<0)throw new IllegalArgumentException();
        }
      }catch(RuntimeException bad){
        if(pending!=null)pending.release();
        Main.gameStatus(-1);
        if(!active)finish(6);
        return;
      }
      stopNature();cancelDeadline();epoch++;releaseVoice();
      if(active)event(9,0);
      active=false;remix=target;voice=pending;
      if(!target){game("",0);prepare(getNoBackupFilesDir().getPath(),rules);}
      trackName="";Main.track("");cmd="play";resumeOnGain=false;
    }
    if (cmd.equals("lab")) {
      remix=false;game("",0);
      stopNature();
      if (active)
        event(9, 0);
      active = false;
      epoch++;
      cancelDeadline();
      releaseVoice();
    }
    if (active && cmd.equals("play") && state != 4)
      return;
    if (!active) {
      File root = new File(getNoBackupFilesDir(), "diagnostics");
      if (init(root.getPath(), gap) != 0) {
        fail(6);
        return;
      }
      active = true;
      lab = cmd.equals("lab");
      if (!lab && !remix) event(23,rules); if(remix)event(34,0);
      quick = gap == 10000;
      due = 0;
      session.setActive(true);
      event(22, android.os.Build.VERSION.SDK_INT);
      event(16, getSystemService(PowerManager.class).isInteractive() ? 1 : 0);
    }
    switch (cmd) {
      case "pause":
        if (state != 4)
          apply(event(2, 0));
        break;
      case "next":
        if(remix)game("",2);
        releaseVoice();
        due = 0;
        apply(event(3, 0));
        break;
      default:
        apply(event(1, 0));
    }
    if(change && active && state!=6){
      prefs.edit().putBoolean("remix",remix).apply();
      Main.gameStatus(remix?1:0);
    }
  }
  @Override
  public int onStartCommand(Intent i, int flags, int startId) {
    startForeground(71, notification());
    if (i != null)
      control.post(() -> command(i.getAction(), i.getLongExtra("gap", 1200000)));
    return START_NOT_STICKY;
  }
  @Override
  public void onDestroy() {
    unregisterReceiver(events);
    control.post(() -> {
      epoch++;
      cancelDeadline();
      releaseVoice();
      manager.abandonAudioFocusRequest(focus);
      if (active) event(9,0);
      stopNature();
      game("",0);
      session.release();
      thread.quit();
    });
    super.onDestroy();
  }
  @Override
  public IBinder onBind(Intent i) {
    return null;
  }
}
