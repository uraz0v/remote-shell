// === START: [2026-12-01] MainActivity для Android (SAF пикер, WindowInsetsController, буфер обмена, Esc/Back) ===
package com.urazov.sshclient;

import android.app.NativeActivity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Looper;
import android.provider.OpenableColumns;
import android.util.Log;
import android.view.KeyEvent;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;

public class MainActivity extends NativeActivity {
    private static final String TAG = "UrazovSSH";
    private static final int REQUEST_PICK_KEY_FILE = 4101;
    private static final int MAX_KEY_FILE_BYTES = 512 * 1024;

    static {
        System.loadLibrary("ssh_client");
    }

    private volatile boolean hideStatusBar = true;

    private static native void nativeOnKeyFilePicked(String path);
    private static native void nativeOnEscapeKey();

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                    new OnBackInvokedCallback() {
                        @Override
                        public void onBackInvoked() {
                            try {
                                nativeOnEscapeKey();
                            } catch (UnsatisfiedLinkError ignored) {
                            }
                        }
                    }
            );
        }
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            applyStatusBarVisibility(this.hideStatusBar);
        }
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int code = event.getKeyCode();
        if (code == KeyEvent.KEYCODE_BACK || code == KeyEvent.KEYCODE_ESCAPE) {
            if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0) {
                try {
                    nativeOnEscapeKey();
                } catch (UnsatisfiedLinkError ignored) {
                }
            }
            return true;
        }
        return super.dispatchKeyEvent(event);
    }

    public void setHideStatusBar(final boolean hide) {
        this.hideStatusBar = hide;
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                applyStatusBarVisibility(hide);
            }
        });
    }

    private void applyStatusBarVisibility(boolean hide) {
        Window window = getWindow();
        if (window == null) {
            return;
        }
        if (hide) {
            window.addFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN);
            window.clearFlags(WindowManager.LayoutParams.FLAG_FORCE_NOT_FULLSCREEN);
        } else {
            window.addFlags(WindowManager.LayoutParams.FLAG_FORCE_NOT_FULLSCREEN);
            window.clearFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN);
        }
        View decor = window.getDecorView();
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController controller = window.getInsetsController();
            if (controller != null) {
                if (hide) {
                    controller.hide(WindowInsets.Type.statusBars());
                    controller.setSystemBarsBehavior(
                            WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                    );
                } else {
                    controller.show(WindowInsets.Type.statusBars());
                }
            }
        }
        if (decor != null) {
            decor.requestApplyInsets();
        }
    }

    public int getStatusBarHeightPx() {
        if (hideStatusBar) {
            return 0;
        }
        if (Build.VERSION.SDK_INT >= 30) {
            Window window = getWindow();
            if (window != null) {
                View decor = window.getDecorView();
                if (decor != null) {
                    WindowInsets root = decor.getRootWindowInsets();
                    if (root != null) {
                        int top = root.getInsets(WindowInsets.Type.statusBars()).top;
                        if (top > 0) {
                            return top;
                        }
                    }
                }
            }
        }
        int resId = getResources().getIdentifier("status_bar_height", "dimen", "android");
        if (resId > 0) {
            return getResources().getDimensionPixelSize(resId);
        }
        return 0;
    }

    public void openKeyFilePicker() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                try {
                    startActivityForResult(intent, REQUEST_PICK_KEY_FILE);
                } catch (Exception ignored) {
                }
            }
        });
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode == REQUEST_PICK_KEY_FILE) {
            if (resultCode == RESULT_OK && data != null && data.getData() != null) {
                Uri uri = data.getData();
                String copied = copyKeyUriToPrivateStorage(uri);
                if (copied != null) {
                    try {
                        nativeOnKeyFilePicked(copied);
                    } catch (UnsatisfiedLinkError ignored) {
                    }
                }
            }
            return;
        }
        super.onActivityResult(requestCode, resultCode, data);
    }

    private String copyKeyUriToPrivateStorage(Uri uri) {
        String displayName = null;
        Cursor cursor = null;
        try {
            cursor = getContentResolver().query(
                    uri,
                    new String[]{OpenableColumns.DISPLAY_NAME},
                    null,
                    null,
                    null
            );
            if (cursor != null && cursor.moveToFirst()) {
                int idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (idx >= 0) {
                    displayName = cursor.getString(idx);
                }
            }
        } catch (Exception ignored) {
        } finally {
            if (cursor != null) {
                cursor.close();
            }
        }

        StringBuilder safe = new StringBuilder();
        if (displayName != null) {
            for (int i = 0; i < displayName.length(); i++) {
                char c = displayName.charAt(i);
                if ((c >= 'a' && c <= 'z')
                        || (c >= 'A' && c <= 'Z')
                        || (c >= '0' && c <= '9')
                        || c == '.' || c == '_' || c == '-') {
                    safe.append(c);
                }
            }
        }
        String safeName = safe.toString();
        if (safeName.isEmpty() || safeName.equals(".") || safeName.equals("..")) {
            safeName = "imported_key";
        }

        File keysDir = new File(getFilesDir(), "keys");
        if (!keysDir.exists() && !keysDir.mkdirs()) {
            return null;
        }
        File outFile = new File(keysDir, safeName);

        try (InputStream in = getContentResolver().openInputStream(uri);
             FileOutputStream out = new FileOutputStream(outFile, false)) {
            if (in == null) {
                return null;
            }
            byte[] buf = new byte[8192];
            int total = 0;
            int n;
            while ((n = in.read(buf)) != -1) {
                total += n;
                if (total > MAX_KEY_FILE_BYTES) {
                    return null;
                }
                out.write(buf, 0, n);
            }
            out.flush();
        } catch (Exception e) {
            Log.e(TAG, "Failed to copy picked key file", e);
            return null;
        }

        outFile.setReadable(false, false);
        outFile.setReadable(true, true);
        outFile.setWritable(false, false);
        outFile.setWritable(true, true);
        outFile.setExecutable(false, false);
        return outFile.getAbsolutePath();
    }

    public String getClipboardText() {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            return readClipboardTextOnUiThread();
        }
        final AtomicReference<String> result = new AtomicReference<>("");
        final CountDownLatch latch = new CountDownLatch(1);
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    result.set(readClipboardTextOnUiThread());
                } finally {
                    latch.countDown();
                }
            }
        });
        try {
            latch.await(500, TimeUnit.MILLISECONDS);
        } catch (InterruptedException ignored) {
            Thread.currentThread().interrupt();
        }
        return result.get();
    }

    private String readClipboardTextOnUiThread() {
        try {
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            if (cm != null && cm.hasPrimaryClip()) {
                ClipData clip = cm.getPrimaryClip();
                if (clip != null && clip.getItemCount() > 0) {
                    CharSequence text = clip.getItemAt(0).coerceToText(this);
                    if (text != null) {
                        return text.toString();
                    }
                }
            }
        } catch (Exception ignored) {
        }
        return "";
    }

    public void setClipboardText(final String text) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
                    if (cm != null) {
                        cm.setPrimaryClip(ClipData.newPlainText("Urazov SSH", text != null ? text : ""));
                    }
                } catch (Exception ignored) {
                }
            }
        });
    }
}
// === END: [2026-12-01] MainActivity для Android (SAF пикер, WindowInsetsController, буфер обмена, Esc/Back) ===
