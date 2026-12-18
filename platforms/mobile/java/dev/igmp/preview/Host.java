package dev.igmp.preview;

import android.app.Application;
import android.content.Intent;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.os.Handler;
import android.os.Looper;

import java.lang.ref.WeakReference;
import java.util.Locale;

/** Process lifetime, independent of the window. No game decisions in Java. */
public final class Host extends Application {
    static { System.loadLibrary("igmp_mobile"); }
    static native void action(int code);
    static final int PLAY = 1, PAUSE = 2, NEXT = 3, STOP = 4, INTERRUPT = 5;
    static final int HIDE = 6, SHOW = 7, BACK = 8;
    static final int IDLE = 0, PREPARING = 1, PLAYING = 2, PAUSED = 3, GAP = 4;

    final Handler main = new Handler(Looper.getMainLooper());
    WeakReference<Main> window = new WeakReference<>(null);
    Playback service;
    private AudioManager manager;
    private AudioFocusRequest focus;
    private boolean ownsFocus, starting;
    int phase;
    boolean zh;
    String title = "", label = "";

    @Override public void onCreate() {
        super.onCreate();
        manager = getSystemService(AudioManager.class);
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
            .setWillPauseWhenDucked(true)
            .setOnAudioFocusChangeListener(change -> {
                if (change < 0) {
                    synchronized (this) {
                        if (!ownsFocus) return;
                    }
                    action(INTERRUPT);
                }
            }, main).build();
    }

    // Called on the Rust owner thread before opening/resuming a device.
    public synchronized boolean claim() {
        if (!ownsFocus) {
            ownsFocus = manager.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
        }
        return ownsFocus;
    }

    synchronized void releaseFocus() {
        if (ownsFocus) {
            ownsFocus = false;
            manager.abandonAudioFocusRequest(focus);
        }
    }

    public boolean chinese() { return "zh".equals(Locale.getDefault().getLanguage()); }
    public String directory() { return getNoBackupFilesDir().getAbsolutePath(); }

    public void leave() {
        main.post(() -> {
            Main current = window.get();
            if (current != null) current.moveTaskToBack(true);
        });
    }

    boolean active() { return phase == PLAYING || phase == GAP; }

    public void update(int value, String track, String pack, boolean language) {
        // Losing focus during a newer play request is avoided by doing the
        // release in the same ordered stream as claim(), not on a later UI tick.
        if (value == IDLE || value == PAUSED) releaseFocus();
        main.post(() -> {
            phase = value;
            title = track;
            label = pack;
            zh = language;
            if (service != null) {
                service.refresh();
            } else if ((active() || value == PREPARING) && !starting) {
                starting = true;
                try {
                    startForegroundService(new Intent(this, Playback.class));
                } catch (IllegalStateException | SecurityException unavailable) {
                    starting = false;
                    action(INTERRUPT);
                }
            }
        });
    }

    void bind(Playback playback) {
        service = playback;
        starting = false;
    }
}
