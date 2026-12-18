package dev.igmp.preview;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;

/** The system transport and notification mirror the one Rust owner. */
public final class Playback extends Service {
    private static final int ID = 21;
    private static final String CHANNEL = "background-playback";
    private Host host;
    private MediaSession session;
    private PowerManager.WakeLock cpu;
    private boolean foreground;
    private final Runnable retire = () -> {
        if (host.phase == Host.PAUSED) {
            stopForeground(STOP_FOREGROUND_REMOVE);
            foreground = false;
            stopSelf();
        }
    };
    private final BroadcastReceiver unplug = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            if (host.active() || host.phase == Host.PREPARING) Host.action(Host.INTERRUPT);
        }
    };

    @Override public void onCreate() {
        super.onCreate();
        host = (Host)getApplication();
        host.bind(this);
        cpu = getSystemService(PowerManager.class).newWakeLock(
            PowerManager.PARTIAL_WAKE_LOCK, "IGMP:Playback");
        cpu.setReferenceCounted(false);
        getSystemService(NotificationManager.class).createNotificationChannel(
            new NotificationChannel(CHANNEL, "IGMP", NotificationManager.IMPORTANCE_LOW));
        session = new MediaSession(this, "IGMP");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPlay() { Host.action(Host.PLAY); }
            @Override public void onPause() { Host.action(Host.PAUSE); }
            @Override public void onSkipToNext() { Host.action(Host.NEXT); }
            @Override public void onStop() { Host.action(Host.STOP); }
        });
        session.setSessionActivity(launch());
        session.setActive(true);
        IntentFilter filter = new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY);
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(unplug, filter, RECEIVER_NOT_EXPORTED);
        else registerReceiver(unplug, filter);
    }

    private PendingIntent launch() {
        return PendingIntent.getActivity(this, 0, new Intent(this, Main.class),
            PendingIntent.FLAG_IMMUTABLE);
    }
    private Notification.Action button(int code, int image, String text) {
        Intent intent = new Intent(this, Playback.class).putExtra("action", code);
        PendingIntent tap = PendingIntent.getService(this, code, intent, PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Action.Builder(
            android.graphics.drawable.Icon.createWithResource(this, image), text, tap).build();
    }
    private String title() {
        if (!host.title.isEmpty()) return host.title;
        if (host.phase == Host.PREPARING) return host.zh ? "正在准备声景…" : "Preparing…";
        return "IGMP";
    }
    private Notification notification() {
        boolean paused = host.phase == Host.PAUSED;
        return new Notification.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setContentTitle(title()).setContentText(host.label)
            .setCategory(Notification.CATEGORY_TRANSPORT)
            .setContentIntent(launch()).setOnlyAlertOnce(true).setShowWhen(false)
            .setOngoing(!paused)
            .addAction(paused
                ? button(Host.PLAY, android.R.drawable.ic_media_play, host.zh ? "播放" : "Play")
                : button(Host.PAUSE, android.R.drawable.ic_media_pause, host.zh ? "暂停" : "Pause"))
            .addAction(button(Host.NEXT, android.R.drawable.ic_media_next, host.zh ? "下一项" : "Next"))
            .addAction(button(Host.STOP, android.R.drawable.ic_menu_close_clear_cancel, host.zh ? "停止" : "Stop"))
            .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken())
                .setShowActionsInCompactView(0, 1, 2)).build();
    }

    void refresh() {
        host.main.removeCallbacks(retire);
        if (host.phase == Host.IDLE) {
            if (cpu.isHeld()) cpu.release();
            if (foreground) stopForeground(STOP_FOREGROUND_REMOVE);
            foreground = false;
            stopSelf();
            return;
        }
        int state = host.active() ? PlaybackState.STATE_PLAYING
            : host.phase == Host.PAUSED ? PlaybackState.STATE_PAUSED : PlaybackState.STATE_BUFFERING;
        long actions = PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE
            | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_STOP | PlaybackState.ACTION_PLAY_PAUSE;
        session.setPlaybackState(new PlaybackState.Builder().setActions(actions)
            .setState(state, PlaybackState.PLAYBACK_POSITION_UNKNOWN, host.active() ? 1f : 0f).build());
        session.setMetadata(new MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE, title())
            .putString(MediaMetadata.METADATA_KEY_ARTIST, host.label).build());
        if (!foreground) {
            startForeground(ID, notification());
            foreground = true;
        } else {
            getSystemService(NotificationManager.class).notify(ID, notification());
        }
        // Do not hold the processor while the user has paused playback.
        if (host.active() && !cpu.isHeld()) cpu.acquire();
        if (!host.active() && cpu.isHeld()) cpu.release();
        if (host.phase == Host.PAUSED) host.main.postDelayed(retire, 5 * 60_000L);
    }

    @Override public int onStartCommand(Intent intent, int flags, int id) {
        // Always fulfill the service start, even for a cancelled selection.
        if (!foreground) {
            startForeground(ID, notification());
            foreground = true;
        }
        int command = intent == null ? 0 : intent.getIntExtra("action", 0);
        if (command >= Host.PLAY && command <= Host.STOP) Host.action(command);
        refresh();
        return START_NOT_STICKY;
    }
    @Override public IBinder onBind(Intent intent) { return null; }
    @Override public void onDestroy() {
        host.main.removeCallbacks(retire);
        host.bind(null);
        unregisterReceiver(unplug);
        session.release();
        if (cpu.isHeld()) cpu.release();
        if (host.active() || host.phase == Host.PREPARING) Host.action(Host.INTERRUPT);
        super.onDestroy();
    }
}
