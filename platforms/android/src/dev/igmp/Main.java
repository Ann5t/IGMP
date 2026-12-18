package dev.igmp;

import android.app.NativeActivity;
import android.content.Intent;
import android.os.Bundle;
import java.util.Locale;
import android.view.*;
import java.io.*;
import android.media.MediaMetadataRetriever;
import android.widget.Toast;

public final class Main extends NativeActivity {
  static {
    System.loadLibrary("igmp_android");
  }
  static native void gameStatus(int value);
  public boolean remixMode(){return getSharedPreferences("scenes",0).getBoolean("remix",false);}
  static native void resourceStatus(int progress);
  private final android.os.Handler ui = new android.os.Handler(android.os.Looper.getMainLooper());
  private final Runnable progress = new Runnable() {
    public void run() {
      if (!resumed) return;
      int value = Playback.progress();
      resourceStatus(value);
      if (value>0 && value<=100) ui.postDelayed(this,1000);
    }
  };
  private void prepareAudio() {
    if (!downloadsEnabled() || !accepted() || remixMode()) return;
    Playback.prepare(getNoBackupFilesDir().getPath(),Playback.rules);
    ui.removeCallbacks(progress);
    ui.post(progress);
  }
  static native void track(String name);
  static native void refresh(int phase, int quick,int world);

  private void record(int kind, long value) {
    Playback.lifecycle(
        new java.io.File(getNoBackupFilesDir(), "diagnostics").getPath(), kind, value);
  }
  public boolean chinese() {
    return Playback.zh=getPreferences(0).getBoolean("zh",Locale.getDefault().getLanguage().equals("zh"));
  }
  public boolean autoPlay(){return getPreferences(0).getBoolean("autoPlay",false);}
  public boolean downloadsEnabled() { return Playback.downloadsEnabled(); }
  private String noticeKey() { return downloadsEnabled() ? "noticeV1" : "noticeLocalV1"; }
  public boolean accepted() {
    return getPreferences(0).getBoolean(noticeKey(),false);
  }
  public boolean acceptNotice() {
    boolean saved=getPreferences(0).edit().putBoolean(noticeKey(),true).commit();
    if (saved) runOnUiThread(this::prepareAudio);
    return saved;
  }
  public int phase() {
    return Playback.phase();
  }
  public int musicPercent() {
    int level=getPreferences(0).getInt("musicPercent",100);
    return Playback.musicPercent=(level>=25 && level<=100 && level%25==0)?level:100;
  }
  public boolean nature() {
    return Playback.nature = getPreferences(0).getBoolean("nature",true);
  }
  public int snapshot(){return Playback.world;}
  public int rules() {
    return Playback.rules = getPreferences(0).getInt("rules",108);
  }
  public boolean fast() {
    return Playback.fast();
  }
  public void command(int code, boolean quick) {
    if (code==33) { runOnUiThread(this::finish); return; }
    if (code==30 || code==31) {
      Playback.zh=code==31;
      getPreferences(0).edit().putBoolean("zh",Playback.zh).apply();
      if(phase()!=0 && phase()!=5) runOnUiThread(()->send("language",0));
      return;
    }
    if (!accepted()) return;
    if(code==40||code==41){
      runOnUiThread(()->send(code==41?"remix":"world",1200000));return;
    }
    if(code==38 || code==39){getPreferences(0).edit().putBoolean("autoPlay",code==39).apply();return;}
    if (code==34) {runOnUiThread(this::prepareAudio);return;}
    if (code >= 100 && code < 280) {
      Playback.rules = code - 100;
      getPreferences(0).edit().putInt("rules", Playback.rules).apply();
      runOnUiThread(this::prepareAudio);
      return;
    }
    if (code>=21 && code<=24) {
      Playback.musicPercent=(code-20)*25;
      getPreferences(0).edit().putInt("musicPercent",Playback.musicPercent).apply();
      if (phase()==7 || phase()==4) runOnUiThread(() -> send("volume",0));
      return;
    }
    if (code == 11 || code == 12) {
      Playback.nature = code == 11;
      getPreferences(0).edit().putBoolean("nature",Playback.nature).apply();
      if (phase() == 1 || phase() == 2 || phase() == 3 || phase() == 7)
        runOnUiThread(() -> send("nature",0));
      return;
    }
    if (code == 8) {
      runOnUiThread(() -> startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
          .addCategory(Intent.CATEGORY_OPENABLE).setType("audio/*")
          .putExtra(Intent.EXTRA_ALLOW_MULTIPLE,true), 80));
      return;
    }
    if (code == 9 || code == 10) {
      runOnUiThread(() -> {
        dim = code == 9;
        display(dim && resumed);
      });
      return;
    }
    String action = switch (code) {
      case 1 -> "play";
      case 2 -> "pause";
      case 3 -> "next";
      default -> "stop";
    };
    runOnUiThread(() -> send(action, quick ? 10000 : 1200000));
  }

  private void send(String action, long gap) {
    record(6, switch (action) {
      case "play" -> 1;
      case "pause" -> 2;
      case "next" -> 3;
      case "lab" -> 4;
      default -> 0;
    });
    startForegroundService(new Intent(this, Playback.class).setAction(action).putExtra("gap", gap));
  }

  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    chinese();musicPercent();nature();rules();
    if (!"dev.igmp.LAB".equals(getIntent().getAction())) {
      prepareAudio();
      if (state==null && accepted() && autoPlay() && phase()==0
          && Intent.ACTION_MAIN.equals(getIntent().getAction())) send("play",1200000);
    }
    try {
      android.content.pm.PackageInfo info = getPackageManager().getPackageInfo(getPackageName(), 0);
      record(1, info.firstInstallTime);
      record(2, info.lastUpdateTime);
      record(3, BuildVersion.code(info));
    } catch (android.content.pm.PackageManager.NameNotFoundException ignored) {
      record(3, -1);
    }
    if (state == null && "dev.igmp.LAB".equals(getIntent().getAction())) {
      send("lab", Math.max(1000, Math.min(1200000, getIntent().getLongExtra("gap", 1200000))));
    }
  }

  @Override
  public void onPause() {
    resumed = false;
    ui.removeCallbacks(progress);
    if (dim) display(false);
    record(5, phase());
    super.onPause();
  }
  @Override
  public void onDestroy() {
    record(7, phase());
    super.onDestroy();
  }
  private static final class BuildVersion {
    @SuppressWarnings("deprecation")
    static long code(android.content.pm.PackageInfo info) {
      return android.os.Build.VERSION.SDK_INT >= 28 ? info.getLongVersionCode() : info.versionCode;
    }
  }
  @Override
  public void onResume() {
    super.onResume();
    resumed = true;
    ui.removeCallbacks(progress);
    ui.postDelayed(progress,700);
    if (dim) display(true);
    record(4, phase());
    track(Playback.trackName);
    refresh(phase(), fast() ? 1 : 0,Playback.world);
  }

  private boolean dim, resumed;
  @SuppressWarnings("deprecation")
  private void display(boolean low) {
    Window window = getWindow();
    int flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;
    if (low) window.addFlags(flag);
    else window.clearFlags(flag);
    WindowManager.LayoutParams params = window.getAttributes();
    params.screenBrightness = low ? 0f : -1f;
    window.setAttributes(params);
    if (android.os.Build.VERSION.SDK_INT >= 30) {
      WindowInsetsController bars = window.getInsetsController();
      if (bars == null) return;
      if (low) {
        bars.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        bars.hide(WindowInsets.Type.systemBars());
      }
      else bars.show(WindowInsets.Type.systemBars());
    } else {
      window.getDecorView().setSystemUiVisibility(low ? View.SYSTEM_UI_FLAG_FULLSCREEN
        | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY : 0);
    }
  }
  @Override protected void onActivityResult(int request,int result,Intent intent) {
    super.onActivityResult(request,result,intent);
    if (request != 80 || result != RESULT_OK || intent == null) return;
    new Thread(() -> {
      android.content.ClipData list = intent.getClipData();
      int total = list == null ? 1 : list.getItemCount();
      int done = 0;
      for (int i=0;i<total;i++) {
        android.net.Uri uri = list == null ? intent.getData() : list.getItemAt(i).getUri();
        if (uri != null && copyAudio(uri)) done++;
      }
      String msg = (chinese() ? "已导入 " : "Imported ") + done + "/" + total;
      runOnUiThread(() -> Toast.makeText(this,msg,Toast.LENGTH_LONG).show());
    },"igmp-import").start();
  }
  private boolean copyAudio(android.net.Uri uri) {
    File dir = new File(getNoBackupFilesDir(),"music");
    if (!dir.isDirectory() && !dir.mkdirs()) return false;
    File temp = null;
    try {
      temp = File.createTempFile("incoming",".part",dir);
      java.security.MessageDigest digest = java.security.MessageDigest.getInstance("SHA-256");
      try (InputStream input = getContentResolver().openInputStream(uri);
           OutputStream out = new FileOutputStream(temp)) {
        byte[] buffer = new byte[65536];
        long size = 0;
        for (int n; (n=input.read(buffer))!=-1;) {
          size += n;
          if (size>268435456) return false;
          digest.update(buffer,0,n);
          out.write(buffer,0,n);
        }
      }
      MediaMetadataRetriever meta = new MediaMetadataRetriever();
      String ext;
      try {
        meta.setDataSource(temp.getPath());
        ext = switch(meta.extractMetadata(MediaMetadataRetriever.METADATA_KEY_MIMETYPE)) {
          case "audio/mpeg" -> ".mp3";
          case "audio/flac" -> ".flac";
          case "audio/x-wav","audio/wav" -> ".wav";
          case "audio/ogg","application/ogg","audio/vorbis" -> ".ogg";
          default -> null;
        };
      } finally { meta.release(); }
      if (ext == null) return false;
      File target = new File(dir,new java.math.BigInteger(1,digest.digest()).toString(16)+ext);
      return target.exists() || temp.renameTo(target);
    } catch (Exception unavailable) { return false; }
    finally { if (temp != null) temp.delete(); }
  }
}
