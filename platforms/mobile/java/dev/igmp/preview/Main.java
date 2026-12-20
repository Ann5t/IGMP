package dev.igmp.preview;

import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.widget.Toast;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.lang.ref.WeakReference;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.Locale;

public final class Main extends NativeActivity {
    private static final int IMPORT = 17;
    private static final String IMPORT_TARGET = "dev.igmp.preview.importTarget";
    private String destination;
    private boolean dim;
    private boolean visible;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (state != null) destination = state.getString(IMPORT_TARGET);
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, () -> Host.action(Host.BACK));
        }
    }
    @Override protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        if (destination != null) state.putString(IMPORT_TARGET, destination);
    }
    @Override protected void onResume() {
        super.onResume();
        ((Host)getApplication()).window = new WeakReference<>(this);
        visible = true;
        Host.action(Host.SHOW);
    }
    @Override protected void onStop() {
        // The window may outlive the Slint event loop while backgrounded.
        // Drop its brightness override synchronously, even if playback ends there.
        visible = false;
        if (dim) display(false);
        Host.action(Host.HIDE);
        super.onStop();
    }
    @Override @SuppressWarnings("deprecation") public void onBackPressed() { Host.action(Host.BACK); }

    /** Only the UI can launch an external link or a user-selected audio import. */
    public void system(int operation, String value) {
        runOnUiThread(() -> {
            try {
                if (operation == 1 && value.startsWith("https://")) {
                    startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(value))
                        .addCategory(Intent.CATEGORY_BROWSABLE));
                } else if (operation == 2) {
                    destination = ImportTarget.save(getNoBackupFilesDir(), new File(value));
                    Intent picker = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
                        .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                    startActivityForResult(picker, IMPORT);
                } else if (operation == 3 || operation == 4) {
                    display(operation == 3 && visible);
                }
            } catch (ActivityNotFoundException | SecurityException unavailable) {
                if (operation == 2) destination = null;
                Toast.makeText(this, ((Host)getApplication()).zh ? "未找到可用的应用" : "No app available",
                    Toast.LENGTH_SHORT).show();
            }
        });
    }

    @SuppressWarnings("deprecation")
    private void display(boolean low) {
        dim = low;
        Window w = getWindow();
        int awake = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;
        if (low) w.addFlags(awake); else w.clearFlags(awake);
        WindowManager.LayoutParams params = w.getAttributes();
        params.screenBrightness = low ? 0f : WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE;
        w.setAttributes(params);
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController bars = w.getInsetsController();
            if (bars == null) return;
            if (low) {
                bars.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                bars.hide(WindowInsets.Type.systemBars());
            } else {
                bars.show(WindowInsets.Type.systemBars());
            }
        } else {
            w.getDecorView().setSystemUiVisibility(low ? View.SYSTEM_UI_FLAG_FULLSCREEN
                | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY : 0);
        }
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != IMPORT) return;
        String target = destination;
        destination = null;
        if (result == RESULT_CANCELED) return;
        Host host = (Host)getApplication();
        boolean zh = host.zh;
        String failure = zh ? "导入失败，请重新选择文件" : "Import failed. Select the files again.";
        if (result != RESULT_OK || data == null || target == null) {
            Toast.makeText(host, failure, Toast.LENGTH_SHORT).show();
            return;
        }
        ClipData list = data.getClipData();
        int total = list == null ? 1 : list.getItemCount();
        new Thread(() -> {
            int copied = 0;
            for (int i = 0; i < total; ++i) {
                Uri uri = list == null ? data.getData() : list.getItemAt(i).getUri();
                if (copy(host, target, uri)) ++copied;
            }
            String summary = copied == 0 ? failure : (zh ? "已导入 " : "Imported ") + copied + "/" + total;
            host.main.post(() -> Toast.makeText(host, summary, Toast.LENGTH_SHORT).show());
        }, "igmp-import").start();
    }

    private static boolean copy(Host host, String relative, Uri uri) {
        if (uri == null || !"content".equals(uri.getScheme())) return false;
        File stage = null;
        try {
            File root = ImportTarget.resolve(host.getNoBackupFilesDir(), relative);
            if (root == null) return false;
            String name;
            try (Cursor cursor = host.getContentResolver().query(uri,
                    new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
                if (cursor == null || !cursor.moveToFirst()) return false;
                name = cursor.getString(0);
            }
            if (name == null || name.length() > 180 || name.startsWith(".") || name.contains("/")
                    || name.contains("\\") || !name.toLowerCase(Locale.ROOT).matches(".+\\.(pcm|ogg|flac|mp3|wav)")) return false;
            boolean raw = name.toLowerCase(Locale.ROOT).endsWith(".pcm");
            int limit = (raw ? 24 : 256) * 1024 * 1024;
            File target = new File(root, name);
            stage = File.createTempFile("import-", ".part", root);
            try (InputStream input = host.getContentResolver().openInputStream(uri);
                 OutputStream output = Files.newOutputStream(stage.toPath())) {
                if (input == null) return false;
                byte[] block = new byte[65536];
                int length = 0;
                for (int count; (count = input.read(block)) != -1;) {
                    length += count;
                    if (length > limit) return false;
                    output.write(block, 0, count);
                }
                if (length == 0 || (raw && length % 2 != 0)) return false;
            }
            Files.move(stage.toPath(), target.toPath(),
                StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
            return true;
        } catch (IOException | RuntimeException invalid) {
            return false;
        } finally {
            if (stage != null) stage.delete();
        }
    }
}
