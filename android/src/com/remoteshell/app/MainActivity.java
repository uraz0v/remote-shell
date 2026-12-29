// === START: [2026-12-08] MainActivity для Remote Shell (com.remoteshell.app) ===
package com.remoteshell.app;
// === END: [2026-12-08] MainActivity для Remote Shell (com.remoteshell.app) ===

import android.Manifest;
import android.app.NativeActivity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.database.Cursor;
// === START: [2026-12-04] Импорты InputManager/InputDevice/InputMethodSubtype для синхронизации раскладки EN/RU ===
import android.hardware.input.InputManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.Looper;
import android.provider.DocumentsContract;
import android.provider.OpenableColumns;
import android.provider.Settings;
import android.text.InputType;
import android.util.Log;
import android.view.InputDevice;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.view.inputmethod.InputMethodSubtype;
// === END: [2026-12-04] Импорты InputManager/InputDevice/InputMethodSubtype для синхронизации раскладки EN/RU ===
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

public class MainActivity extends NativeActivity {
    private static final String TAG = "RemoteShell";
    private static final String NOTIF_CHANNEL_ID = "remote_shell_commands_v1";
    private static final int REQUEST_PICK_KEY_FILE = 4101;
    private static final int REQUEST_PICK_SFTP_FILES = 4102;
    private static final int REQUEST_PICK_SFTP_FOLDER = 4103;
    private static final int REQUEST_POST_NOTIF = 4104;
    // === START: [2026-12-08] Коды запросов SAF для выбора/создания файла синхронизации ===
    private static final int REQUEST_PICK_SYNC_FILE = 4105;
    private static final int REQUEST_CREATE_SYNC_FILE = 4106;
    // === END: [2026-12-08] Коды запросов SAF для выбора/создания файла синхронизации ===
    private static final int MAX_KEY_FILE_BYTES = 512 * 1024;

    private volatile boolean hideStatusBar = true;
    private volatile boolean softKeyboardShown = false;
    private volatile int cachedImeBottomPx = 0;
    private volatile boolean cachedShowExtraKeys = false;
    private volatile boolean wasHardwareKeyboardAttached = false;
    private volatile boolean forceSoftKeyboard = false;
    private final AtomicInteger notifIdCounter = new AtomicInteger(100);
    private ImeBridgeView imeBridgeView;
    // === START: [2026-12-04] Слушатель изменения системной раскладки аппаратной клавиатуры ===
    private InputManager inputManager;
    private InputManager.InputDeviceListener inputDeviceListener;
    // === END: [2026-12-04] Слушатель изменения системной раскладки аппаратной клавиатуры ===

    static {
        System.loadLibrary("ssh_client");
    }

    private static native void nativeOnKeyFilePicked(String path);
    private static native void nativeOnSftpUploadPicked(String[] paths);
    private static native void nativeOnEscapeKey();
    private static native void nativeOnImeCommitText(String text);
    private static native void nativeOnImeBackspace(int count);
    // === START: [2026-12-04] JNI-мост для навигационных и функциональных клавиш (Home/End/PageUp/PageDown и др.) и раскладки ===
    private static native void nativeOnSpecialKey(int keyCode, boolean shift);
    private static native void nativeOnLayoutChanged(boolean isRu);
    private static native void nativeOnImeInsetsChanged(int bottomPx, boolean showExtraKeys);
    private static native void nativeOnAppStopped();
    // === START: [2026-12-09] JNI-колбэк выбора/создания файла синхронизации с флагом writable ===
    private static native void nativeOnSyncUriPicked(String uriString, String displayName, boolean writable);
    // === END: [2026-12-09] JNI-колбэк выбора/создания файла синхронизации с флагом writable ===
    // === END: [2026-12-04] JNI-мост для навигационных и функциональных клавиш (Home/End/PageUp/PageDown и др.) и раскладки ===

    private class TerminalInputConnection extends BaseInputConnection {
        private String lastComposing = "";

        TerminalInputConnection(View targetView) {
            super(targetView, false);
        }

        private void emitDiff(String nextText, boolean clearComposingAfter) {
            if (nextText == null) {
                nextText = "";
            }
            int common = 0;
            int minLen = Math.min(lastComposing.length(), nextText.length());
            while (common < minLen && lastComposing.charAt(common) == nextText.charAt(common)) {
                common++;
            }
            int toDelete = lastComposing.length() - common;
            if (toDelete > 0) {
                int cpDelete = lastComposing.codePointCount(common, lastComposing.length());
                if (cpDelete > 0) {
                    try {
                        nativeOnImeBackspace(cpDelete);
                    } catch (UnsatisfiedLinkError ignored) {
                    }
                }
            }
            if (common < nextText.length()) {
                String added = nextText.substring(common);
                try {
                    nativeOnImeCommitText(added);
                } catch (UnsatisfiedLinkError ignored) {
                }
            }
            lastComposing = clearComposingAfter ? "" : nextText;
        }

        @Override
        public boolean setComposingText(CharSequence text, int newCursorPosition) {
            emitDiff(text != null ? text.toString() : "", false);
            return true;
        }

        @Override
        public boolean finishComposingText() {
            lastComposing = "";
            return true;
        }

        @Override
        public boolean commitText(CharSequence text, int newCursorPosition) {
            String next = text != null ? text.toString() : "";
            if (!lastComposing.isEmpty()) {
                emitDiff(next, true);
            } else if (!next.isEmpty()) {
                try {
                    nativeOnImeCommitText(next);
                } catch (UnsatisfiedLinkError ignored) {
                }
            }
            return true;
        }

        @Override
        public boolean deleteSurroundingText(int beforeLength, int afterLength) {
            if (beforeLength > 0) {
                if (!lastComposing.isEmpty()) {
                    lastComposing = "";
                }
                try {
                    nativeOnImeBackspace(beforeLength);
                } catch (UnsatisfiedLinkError ignored) {
                }
                return true;
            }
            return super.deleteSurroundingText(beforeLength, afterLength);
        }

        @Override
        public boolean sendKeyEvent(KeyEvent event) {
            if (event != null) {
                int code = event.getKeyCode();
                // === START: [2026-12-04] Перехват Home/End/PageUp/PageDown и спецклавиш от KeyMapper/IME ===
                int mapped = mapSpecialKeyCode(event);
                if (mapped != 0 || isImeSpecialKey(code)) {
                    if (event.getAction() == KeyEvent.ACTION_DOWN) {
                        lastComposing = "";
                        try {
                            nativeOnSpecialKey(mapped != 0 ? mapped : code, event.isShiftPressed());
                        } catch (UnsatisfiedLinkError ignored) {
                        }
                    }
                    return true;
                }
                // === END: [2026-12-04] Перехват Home/End/PageUp/PageDown и спецклавиш от KeyMapper/IME ===
                if (event.getAction() == KeyEvent.ACTION_DOWN) {
                    if (code == KeyEvent.KEYCODE_DEL) {
                        lastComposing = "";
                        try {
                            nativeOnImeBackspace(1);
                        } catch (UnsatisfiedLinkError ignored) {
                        }
                        return true;
                    }
                    if (code == KeyEvent.KEYCODE_ENTER || code == KeyEvent.KEYCODE_NUMPAD_ENTER) {
                        lastComposing = "";
                        try {
                            nativeOnImeCommitText("\n");
                        } catch (UnsatisfiedLinkError ignored) {
                        }
                        return true;
                    }
                } else if (event.getAction() == KeyEvent.ACTION_UP) {
                    if (code == KeyEvent.KEYCODE_DEL || code == KeyEvent.KEYCODE_ENTER || code == KeyEvent.KEYCODE_NUMPAD_ENTER) {
                        return true;
                    }
                }
            }
            return super.sendKeyEvent(event);
        }

        // === START: [2026-12-18] Явный возврат пустого текста вокруг курсора для снижения задержки IME ===
        @Override
        public CharSequence getTextBeforeCursor(int n, int flags) {
            return "";
        }

        @Override
        public CharSequence getTextAfterCursor(int n, int flags) {
            return "";
        }
        // === END: [2026-12-18] Явный возврат пустого текста вокруг курсора для снижения задержки IME ===
    }

    private class ImeBridgeView extends View {
        ImeBridgeView(Context context) {
            super(context);
            setFocusable(true);
            setFocusableInTouchMode(true);
        }

        @Override
        public boolean onCheckIsTextEditor() {
            return !isHardwareKeyboardAttached() || forceSoftKeyboard;
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo outAttrs) {
            if (isHardwareKeyboardAttached() && !forceSoftKeyboard) {
                return null;
            }
            outAttrs.inputType = InputType.TYPE_CLASS_TEXT
                    | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                    | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
            outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI
                    | EditorInfo.IME_FLAG_NO_FULLSCREEN
                    | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
                    | EditorInfo.IME_ACTION_NONE;
            return new TerminalInputConnection(this);
        }
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        imeBridgeView = new ImeBridgeView(this);
        addContentView(imeBridgeView, new ViewGroup.LayoutParams(1, 1));
        wasHardwareKeyboardAttached = isHardwareKeyboardAttached();
        updateImeBridgeForHardwareKeyboard();
        ensureNotificationChannel();
        // === START: [2026-12-04] Подписка на InputDeviceListener для синхронизации раскладки EN/RU ===
        inputManager = (InputManager) getSystemService(Context.INPUT_SERVICE);
        if (inputManager != null) {
            inputDeviceListener = new InputManager.InputDeviceListener() {
                @Override
                public void onInputDeviceAdded(int deviceId) {
                    syncHardwareKeyboardLayout();
                    handleHardwareKeyboardTransition();
                }

                @Override
                public void onInputDeviceRemoved(int deviceId) {
                    syncHardwareKeyboardLayout();
                    handleHardwareKeyboardTransition();
                }

                @Override
                public void onInputDeviceChanged(int deviceId) {
                    syncHardwareKeyboardLayout();
                }
            };
            inputManager.registerInputDeviceListener(inputDeviceListener, null);
        }
        syncHardwareKeyboardLayout();
        // === END: [2026-12-04] Подписка на InputDeviceListener для синхронизации раскладки EN/RU ===
        // === START: [2026-12-04] Отслеживание появления/скрытия экранной клавиатуры через OnApplyWindowInsetsListener ===
        if (Build.VERSION.SDK_INT >= 30 && getWindow() != null) {
            View decor = getWindow().getDecorView();
            if (decor != null) {
                decor.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
                    @Override
                    public WindowInsets onApplyWindowInsets(View v, WindowInsets insets) {
                        if (isHardwareKeyboardAttached() && !forceSoftKeyboard) {
                            if (insets.isVisible(WindowInsets.Type.ime()) && getWindow() != null) {
                                WindowInsetsController c = getWindow().getInsetsController();
                                if (c != null) {
                                    c.hide(WindowInsets.Type.ime());
                                }
                            }
                            notifyImeState(0, false);
                        } else {
                            int imeBottom = insets.isVisible(WindowInsets.Type.ime())
                                    ? insets.getInsets(WindowInsets.Type.ime()).bottom
                                    : 0;
                            boolean showExtra = imeBottom > 20;
                            notifyImeState(imeBottom, showExtra);
                        }
                        return v.onApplyWindowInsets(insets);
                    }
                });
            }
        }
        // === END: [2026-12-04] Отслеживание появления/скрытия экранной клавиатуры через OnApplyWindowInsetsListener ===
        if (Build.VERSION.SDK_INT >= 33) {
            if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                    != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, REQUEST_POST_NOTIF);
            }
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

    // === START: [2026-12-04] Маппинг Meta+стрелки и навигационных клавиш (Home/End/PageUp/PageDown) ===
    private int mapSpecialKeyCode(KeyEvent event) {
        if (event == null) {
            return 0;
        }
        int code = event.getKeyCode();
        if (event.isMetaPressed() && !event.isCtrlPressed() && !event.isAltPressed()) {
            if (code == KeyEvent.KEYCODE_DPAD_UP) return KeyEvent.KEYCODE_PAGE_UP;
            if (code == KeyEvent.KEYCODE_DPAD_DOWN) return KeyEvent.KEYCODE_PAGE_DOWN;
            if (code == KeyEvent.KEYCODE_DPAD_LEFT) return KeyEvent.KEYCODE_MOVE_HOME;
            if (code == KeyEvent.KEYCODE_DPAD_RIGHT) return KeyEvent.KEYCODE_MOVE_END;
        }
        if (code == KeyEvent.KEYCODE_MOVE_HOME
                || code == KeyEvent.KEYCODE_MOVE_END
                || code == KeyEvent.KEYCODE_PAGE_UP
                || code == KeyEvent.KEYCODE_PAGE_DOWN) {
            return code;
        }
        return 0;
    }

    private boolean isImeSpecialKey(int code) {
        return code == KeyEvent.KEYCODE_MOVE_HOME
                || code == KeyEvent.KEYCODE_MOVE_END
                || code == KeyEvent.KEYCODE_PAGE_UP
                || code == KeyEvent.KEYCODE_PAGE_DOWN
                || code == KeyEvent.KEYCODE_FORWARD_DEL
                || code == KeyEvent.KEYCODE_INSERT
                || code == KeyEvent.KEYCODE_TAB
                || code == KeyEvent.KEYCODE_ESCAPE
                || code == KeyEvent.KEYCODE_DPAD_UP
                || code == KeyEvent.KEYCODE_DPAD_DOWN
                || code == KeyEvent.KEYCODE_DPAD_LEFT
                || code == KeyEvent.KEYCODE_DPAD_RIGHT
                || (code >= KeyEvent.KEYCODE_F1 && code <= KeyEvent.KEYCODE_F12);
    }
    // === END: [2026-12-04] Маппинг Meta+стрелки и навигационных клавиш (Home/End/PageUp/PageDown) ===

    // === START: [2026-12-04] Синхронизация системной раскладки аппаратной клавиатуры (EN/RU) ===
    private void notifyLayoutChanged(boolean isRu) {
        try {
            nativeOnLayoutChanged(isRu);
        } catch (UnsatisfiedLinkError ignored) {
        }
    }

    private void syncHardwareKeyboardLayout() {
        try {
            for (int id : InputDevice.getDeviceIds()) {
                InputDevice dev = InputDevice.getDevice(id);
                if (dev != null
                        && !dev.isVirtual()
                        && (dev.getSources() & InputDevice.SOURCE_KEYBOARD) == InputDevice.SOURCE_KEYBOARD
                        && dev.getKeyboardType() == InputDevice.KEYBOARD_TYPE_ALPHABETIC) {
                    KeyCharacterMap kcm = dev.getKeyCharacterMap();
                    if (kcm != null) {
                        int ch = kcm.get(KeyEvent.KEYCODE_Q, 0);
                        if (ch >= 0x0400 && ch <= 0x04FF) {
                            notifyLayoutChanged(true);
                            return;
                        }
                        if (ch == 'q' || ch == 'Q') {
                            notifyLayoutChanged(false);
                            return;
                        }
                    }
                }
            }
            InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
            if (imm != null) {
                InputMethodSubtype sub = imm.getCurrentInputMethodSubtype();
                if (sub != null) {
                    String tag = Build.VERSION.SDK_INT >= 24 ? sub.getLanguageTag() : sub.getLocale();
                    if (tag == null || tag.isEmpty()) {
                        tag = sub.getLocale();
                    }
                    if (tag != null) {
                        String low = tag.toLowerCase();
                        if (low.startsWith("ru")) {
                            notifyLayoutChanged(true);
                        } else if (low.startsWith("en")) {
                            notifyLayoutChanged(false);
                        }
                    }
                }
            }
        } catch (Exception ignored) {
        }
    }

    // === START: [2026-12-04] Отслеживание подключения/отключения чехла-клавиатуры и синхронизация IME ===
    private boolean isHardwareKeyboardAttached() {
        Configuration cfg = getResources().getConfiguration();
        if (cfg != null
                && cfg.keyboard == Configuration.KEYBOARD_QWERTY
                && cfg.hardKeyboardHidden == Configuration.HARDKEYBOARDHIDDEN_NO) {
            return true;
        }
        for (int id : InputDevice.getDeviceIds()) {
            InputDevice dev = InputDevice.getDevice(id);
            if (dev != null
                    && !dev.isVirtual()
                    && (Build.VERSION.SDK_INT < 29 || dev.isExternal())
                    && (dev.getSources() & InputDevice.SOURCE_KEYBOARD) == InputDevice.SOURCE_KEYBOARD
                    && dev.getKeyboardType() == InputDevice.KEYBOARD_TYPE_ALPHABETIC) {
                return true;
            }
        }
        return false;
    }

    private void notifyImeState(int imeBottom, boolean showExtra) {
        if (imeBottom < 0) {
            imeBottom = 0;
        }
        if (imeBottom != cachedImeBottomPx || showExtra != cachedShowExtraKeys) {
            cachedImeBottomPx = imeBottom;
            cachedShowExtraKeys = showExtra;
            try {
                nativeOnImeInsetsChanged(imeBottom, showExtra);
            } catch (UnsatisfiedLinkError ignored) {
            }
        }
    }

    private void refreshImeState() {
        if (isHardwareKeyboardAttached() && !forceSoftKeyboard) {
            notifyImeState(0, false);
            return;
        }
        if (Build.VERSION.SDK_INT >= 30 && getWindow() != null) {
            View decor = getWindow().getDecorView();
            if (decor != null) {
                WindowInsets root = decor.getRootWindowInsets();
                int imeBottom = (root != null && root.isVisible(WindowInsets.Type.ime()))
                        ? root.getInsets(WindowInsets.Type.ime()).bottom
                        : 0;
                boolean showExtra = (!isHardwareKeyboardAttached() || forceSoftKeyboard) && imeBottom > 20;
                notifyImeState(imeBottom, showExtra);
            }
        }
    }

    private void refreshImeStateDelayed() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                refreshImeState();
                if (imeBridgeView != null) {
                    imeBridgeView.postDelayed(new Runnable() {
                        @Override
                        public void run() {
                            refreshImeState();
                        }
                    }, 150);
                }
            }
        });
    }

    // === START: [2026-12-04] Полное отключение ImeBridgeView (View.GONE + restartInput) при подключённом чехле-клавиатуре ===
    private void updateImeBridgeForHardwareKeyboard() {
        if (imeBridgeView == null) {
            return;
        }
        InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        if (isHardwareKeyboardAttached() && !forceSoftKeyboard) {
            imeBridgeView.setVisibility(View.GONE);
            imeBridgeView.setEnabled(false);
            imeBridgeView.setFocusable(false);
            imeBridgeView.setFocusableInTouchMode(false);
            imeBridgeView.clearFocus();
            if (imm != null) {
                imm.restartInput(imeBridgeView);
                View decor = getWindow() != null ? getWindow().getDecorView() : null;
                if (decor != null) {
                    imm.hideSoftInputFromWindow(decor.getWindowToken(), 0);
                }
            }
            if (Build.VERSION.SDK_INT >= 30 && getWindow() != null) {
                WindowInsetsController c = getWindow().getInsetsController();
                if (c != null) {
                    c.hide(WindowInsets.Type.ime());
                }
            }
            softKeyboardShown = false;
            notifyImeState(0, false);
        } else {
            imeBridgeView.setVisibility(View.VISIBLE);
            imeBridgeView.setEnabled(true);
            imeBridgeView.setFocusable(true);
            imeBridgeView.setFocusableInTouchMode(true);
            if (!imeBridgeView.hasFocus()) {
                imeBridgeView.requestFocus();
            }
        }
    }

    private void handleHardwareKeyboardTransition() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                forceSoftKeyboard = false;
                boolean nowAttached = isHardwareKeyboardAttached();
                boolean justDetached = wasHardwareKeyboardAttached && !nowAttached;
                wasHardwareKeyboardAttached = nowAttached;
                updateImeBridgeForHardwareKeyboard();
                if (justDetached) {
                    showSoftKeyboardNow();
                    refreshImeStateDelayed();
                } else if (!nowAttached) {
                    refreshImeStateDelayed();
                }
            }
        });
    }
    // === END: [2026-12-04] Полное отключение ImeBridgeView (View.GONE + restartInput) при подключённом чехле-клавиатуре ===

    // === START: [2026-12-04] Явный показ экранной клавиатуры при отключении чехла или нажатии ⌨ ===
    private void showSoftKeyboardNow() {
        if (imeBridgeView == null || isNonVisualImeActive()) {
            return;
        }
        final InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        if (imm == null) {
            return;
        }
        imeBridgeView.setVisibility(View.VISIBLE);
        imeBridgeView.setEnabled(true);
        imeBridgeView.setFocusable(true);
        imeBridgeView.setFocusableInTouchMode(true);
        imeBridgeView.requestFocus();
        imeBridgeView.post(new Runnable() {
            @Override
            public void run() {
                imm.restartInput(imeBridgeView);
                imm.showSoftInput(imeBridgeView, InputMethodManager.SHOW_IMPLICIT);
                if (Build.VERSION.SDK_INT >= 30 && getWindow() != null) {
                    WindowInsetsController c = getWindow().getInsetsController();
                    if (c != null) {
                        c.show(WindowInsets.Type.ime());
                    }
                }
            }
        });
        softKeyboardShown = true;
    }
    // === END: [2026-12-04] Явный показ экранной клавиатуры при отключении чехла или нажатии ⌨ ===

    @Override
    public void onConfigurationChanged(Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        forceSoftKeyboard = false;
        boolean nowAttached = (newConfig != null && newConfig.hardKeyboardHidden == Configuration.HARDKEYBOARDHIDDEN_NO)
                || isHardwareKeyboardAttached();
        boolean justDetached = wasHardwareKeyboardAttached && !nowAttached;
        wasHardwareKeyboardAttached = nowAttached;
        syncHardwareKeyboardLayout();
        updateImeBridgeForHardwareKeyboard();
        if (justDetached) {
            showSoftKeyboardNow();
            refreshImeStateDelayed();
        } else if (!nowAttached) {
            refreshImeStateDelayed();
        }
    }
    // === END: [2026-12-04] Отслеживание подключения/отключения чехла-клавиатуры и синхронизация IME ===

    @Override
    protected void onResume() {
        super.onResume();
// === START: [2026-12-18] Автопродолжение установки APK после выдачи разрешения ===
        if (pendingInstallApkPath != null) {
            if (Build.VERSION.SDK_INT < 26 || getPackageManager().canRequestPackageInstalls()) {
                String path = pendingInstallApkPath;
                pendingInstallApkPath = null;
                launchPackageInstallerIntent(new File(path));
            }
        }
// === END: [2026-12-18] Автопродолжение установки APK после выдачи разрешения ===
        wasHardwareKeyboardAttached = isHardwareKeyboardAttached();
        syncHardwareKeyboardLayout();
        updateImeBridgeForHardwareKeyboard();
        refreshImeState();
    }

    @Override
    protected void onStop() {
        try {
            nativeOnAppStopped();
        } catch (UnsatisfiedLinkError ignored) {
        }
        super.onStop();
    }

    @Override
    protected void onDestroy() {
        if (inputManager != null && inputDeviceListener != null) {
            inputManager.unregisterInputDeviceListener(inputDeviceListener);
            inputDeviceListener = null;
        }
        super.onDestroy();
    }
    // === END: [2026-12-04] Синхронизация системной раскладки аппаратной клавиатуры (EN/RU) ===

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            applyStatusBarVisibility(this.hideStatusBar);
            syncHardwareKeyboardLayout();
            refreshImeState();
            // === START: [2026-12-04] Фокус на imeBridgeView только без чехла-клавиатуры (чтобы не перекрывать нижнюю строку) ===
            updateImeBridgeForHardwareKeyboard();
            // === END: [2026-12-04] Фокус на imeBridgeView только без чехла-клавиатуры (чтобы не перекрывать нижнюю строку) ===
        }
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int code = event.getKeyCode();
        int scan = event.getScanCode();
        boolean isDown = event.getAction() == KeyEvent.ACTION_DOWN;

        if (code == KeyEvent.KEYCODE_BACK || code == KeyEvent.KEYCODE_ESCAPE
                || (scan == 1 && code == KeyEvent.KEYCODE_GRAVE)) {
            if (isDown && event.getRepeatCount() == 0) {
                try {
                    nativeOnEscapeKey();
                } catch (UnsatisfiedLinkError ignored) {
                }
            }
            return true;
        }
        // === START: [2026-12-04] Перехват Command+стрелки и Home/End/PageUp/PageDown до системной обработки ===
        int navCode = mapSpecialKeyCode(event);
        if (navCode != 0) {
            if (isDown) {
                try {
                    nativeOnSpecialKey(navCode, event.isShiftPressed());
                } catch (UnsatisfiedLinkError ignored) {
                }
            }
            return true;
        }
        // === END: [2026-12-04] Перехват Command+стрелки и Home/End/PageUp/PageDown до системной обработки ===
        // === START: [2026-12-04] Определение текущей системной раскладки по Unicode-символу аппаратной клавиши ===
        if (isDown && code >= KeyEvent.KEYCODE_A && code <= KeyEvent.KEYCODE_Z) {
            int u = event.getUnicodeChar(0);
            if (u >= 0x0400 && u <= 0x04FF) {
                notifyLayoutChanged(true);
            } else if ((u >= 'a' && u <= 'z') || (u >= 'A' && u <= 'Z')) {
                notifyLayoutChanged(false);
            }
        }
        // === END: [2026-12-04] Определение текущей системной раскладки по Unicode-символу аппаратной клавиши ===
        return super.dispatchKeyEvent(event);
    }

    public void showInputMethodPicker() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
                    if (imm != null) {
                        imm.showInputMethodPicker();
                    }
                } catch (Exception ignored) {
                }
            }
        });
    }

    // === START: [2026-12-04] Надёжное переключение экранной клавиатуры, проверка KeyMapper и высоты IME ===
    private boolean isImeVisible() {
        if (Build.VERSION.SDK_INT >= 30) {
            Window window = getWindow();
            if (window != null) {
                View decor = window.getDecorView();
                if (decor != null) {
                    WindowInsets root = decor.getRootWindowInsets();
                    if (root != null) {
                        return root.isVisible(WindowInsets.Type.ime());
                    }
                }
            }
        }
        return softKeyboardShown;
    }

    public int getImeBottomInsetPx() {
        if (Build.VERSION.SDK_INT >= 30) {
            Window window = getWindow();
            if (window != null) {
                View decor = window.getDecorView();
                if (decor != null) {
                    WindowInsets root = decor.getRootWindowInsets();
                    if (root != null) {
                        return root.getInsets(WindowInsets.Type.ime()).bottom;
                    }
                }
            }
        }
        return 0;
    }

    private boolean isNonVisualImeActive() {
        try {
            String ime = Settings.Secure.getString(getContentResolver(), Settings.Secure.DEFAULT_INPUT_METHOD);
            return ime != null && ime.toLowerCase().contains("keymapper");
        } catch (Exception ignored) {
            return false;
        }
    }

    public void toggleSoftKeyboard() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    final InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
                    if (imm == null || imeBridgeView == null) {
                        return;
                    }
                    if (isImeVisible()) {
                        forceSoftKeyboard = false;
                        imm.hideSoftInputFromWindow(imeBridgeView.getWindowToken(), 0);
                        softKeyboardShown = false;
                        notifyImeState(0, false);
                        if (isHardwareKeyboardAttached()) {
                            updateImeBridgeForHardwareKeyboard();
                        } else {
                            refreshImeStateDelayed();
                        }
                    } else {
                        if (isNonVisualImeActive()) {
                            imm.showInputMethodPicker();
                            return;
                        }
                        if (isHardwareKeyboardAttached()) {
                            forceSoftKeyboard = true;
                        }
                        showSoftKeyboardNow();
                    }
                } catch (Exception e) {
                    Log.e(TAG, "toggleSoftKeyboard failed", e);
                }
            }
        });
    }

    // === START: [2026-12-18] Явное открытие и скрытие экранной клавиатуры ===
    public void showSoftKeyboard() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    if (isHardwareKeyboardAttached() && !forceSoftKeyboard) {
                        return;
                    }
                    if (!isImeVisible()) {
                        showSoftKeyboardNow();
                    }
                } catch (Exception e) {
                    Log.e(TAG, "showSoftKeyboard failed", e);
                }
            }
        });
    }

    public void hideSoftKeyboard() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    final InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
                    if (imm == null || imeBridgeView == null) {
                        return;
                    }
                    if (isImeVisible()) {
                        forceSoftKeyboard = false;
                        imm.hideSoftInputFromWindow(imeBridgeView.getWindowToken(), 0);
                        softKeyboardShown = false;
                        notifyImeState(0, false);
                        refreshImeStateDelayed();
                    }
                } catch (Exception e) {
                    Log.e(TAG, "hideSoftKeyboard failed", e);
                }
            }
        });
    }
    // === END: [2026-12-18] Явное открытие и скрытие экранной клавиатуры ===
    // === END: [2026-12-04] Надёжное переключение экранной клавиатуры, проверка KeyMapper и высоты IME ===

// === START: [2026-12-18] Установка APK-обновлений через SyncFileProvider и REQUEST_INSTALL_PACKAGES ===
    private String pendingInstallApkPath = null;

    public String getCacheUpdateDirPath() {
        File dir = new File(getCacheDir(), "apk_updates");
        if (!dir.exists()) {
            dir.mkdirs();
        }
        return dir.getAbsolutePath();
    }

    private void launchPackageInstallerIntent(File stagedApk) {
        try {
            Uri apkUri = SyncFileProvider.apkUriForFile(stagedApk);
            Intent intent = new Intent(Intent.ACTION_VIEW);
            intent.setDataAndType(apkUri, "application/vnd.android.package-archive");
            intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(intent);
        } catch (Exception e) {
            Log.e(TAG, "launchPackageInstallerIntent failed", e);
        }
    }

    public String installApk(final String apkFilePath) {
        try {
            if (apkFilePath == null || apkFilePath.isEmpty()) {
                return "ERR:Пустой путь к APK";
            }
            File src = new File(apkFilePath);
            if (!src.exists() || src.length() == 0) {
                return "ERR:Файл APK не найден";
            }
            File updateDir = new File(getCacheDir(), "apk_updates");
            if (!updateDir.exists()) {
                updateDir.mkdirs();
            }
            final File staged = new File(updateDir, "Remote-Shell-update.apk");
            if (!src.getAbsolutePath().equals(staged.getAbsolutePath())) {
                try (java.io.InputStream in = new java.io.FileInputStream(src);
                     java.io.OutputStream out = new java.io.FileOutputStream(staged)) {
                    byte[] buf = new byte[8192];
                    int n;
                    while ((n = in.read(buf)) > 0) {
                        out.write(buf, 0, n);
                    }
                }
            }
            if (Build.VERSION.SDK_INT >= 26 && !getPackageManager().canRequestPackageInstalls()) {
                pendingInstallApkPath = staged.getAbsolutePath();
                runOnUiThread(new Runnable() {
                    @Override
                    public void run() {
                        try {
                            Intent permIntent = new Intent(
                                    android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                                    Uri.parse("package:" + getPackageName())
                            );
                            permIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                            startActivity(permIntent);
                        } catch (Exception e) {
                            Log.e(TAG, "open unknown sources settings failed", e);
                        }
                    }
                });
                return "NEED_PERMISSION";
            }
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    launchPackageInstallerIntent(staged);
                }
            });
            return "LAUNCHED";
        } catch (Exception e) {
            Log.e(TAG, "installApk failed", e);
            return "ERR:" + e.getMessage();
        }
    }
// === END: [2026-12-18] Установка APK-обновлений через SyncFileProvider и REQUEST_INSTALL_PACKAGES ===

    private void ensureNotificationChannel() {
        if (Build.VERSION.SDK_INT >= 26) {
            NotificationManager nm = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm != null && nm.getNotificationChannel(NOTIF_CHANNEL_ID) == null) {
                NotificationChannel ch = new NotificationChannel(
                        NOTIF_CHANNEL_ID,
                        "Remote Shell (уведомления)",
                        NotificationManager.IMPORTANCE_HIGH
                );
                ch.setDescription("Всплывающие уведомления о завершении команд");
                ch.enableVibration(true);
                ch.setLockscreenVisibility(Notification.VISIBILITY_PUBLIC);
                nm.createNotificationChannel(ch);
            }
        }
    }

    public void showNotification(final String title, final String body) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    ensureNotificationChannel();
                    NotificationManager nm = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
                    if (nm == null) {
                        return;
                    }
                    Notification.Builder builder = Build.VERSION.SDK_INT >= 26
                            ? new Notification.Builder(MainActivity.this, NOTIF_CHANNEL_ID)
                            : new Notification.Builder(MainActivity.this);
                    builder.setSmallIcon(android.R.drawable.stat_notify_more)
                            .setContentTitle(title != null ? title : "Remote Shell")
                            .setContentText(body != null ? body : "")
                            .setDefaults(Notification.DEFAULT_ALL)
                            .setAutoCancel(true);
                    if (Build.VERSION.SDK_INT < 26) {
                        //noinspection deprecation
                        builder.setPriority(Notification.PRIORITY_HIGH);
                    }
                    if (Build.VERSION.SDK_INT >= 16) {
                        builder.setStyle(new Notification.BigTextStyle().bigText(body != null ? body : ""));
                    }
                    nm.notify(notifIdCounter.incrementAndGet(), builder.build());
                } catch (Exception e) {
                    Log.e(TAG, "showNotification failed", e);
                }
            }
        });
    }

    public String getDownloadsDirPath() {
        File dl = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS);
        File target = new File(dl, "RemoteShell");
        if (!target.exists()) {
            //noinspection ResultOfMethodCallIgnored
            target.mkdirs();
        }
        return target.getAbsolutePath();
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

    public void openSftpFilesPicker() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                intent.setType("*/*");
                try {
                    startActivityForResult(intent, REQUEST_PICK_SFTP_FILES);
                } catch (Exception ignored) {
                }
            }
        });
    }

    public void openSftpFolderPicker() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
                try {
                    startActivityForResult(intent, REQUEST_PICK_SFTP_FOLDER);
                } catch (Exception ignored) {
                }
            }
        });
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode == REQUEST_PICK_KEY_FILE) {
            if (resultCode == RESULT_OK && data != null && data.getData() != null) {
                final Uri pickedUri = data.getData();
                new Thread(() -> {
                    String copied = copyKeyUriToPrivateStorage(pickedUri);
                    if (copied != null) {
                        try {
                            nativeOnKeyFilePicked(copied);
                        } catch (UnsatisfiedLinkError ignored) {
                        }
                    }
                }, "rshell-key-import").start();
            }
            return;
        }
        if (requestCode == REQUEST_PICK_SFTP_FILES) {
            if (resultCode == RESULT_OK && data != null) {
                final List<Uri> uris = new ArrayList<>();
                ClipData clip = data.getClipData();
                if (clip != null) {
                    for (int i = 0; i < clip.getItemCount(); i++) {
                        Uri u = clip.getItemAt(i).getUri();
                        if (u != null) {
                            uris.add(u);
                        }
                    }
                } else if (data.getData() != null) {
                    uris.add(data.getData());
                }
                if (!uris.isEmpty()) {
                    new Thread(() -> {
                        List<String> paths = new ArrayList<>();
                        File stageDir = new File(getCacheDir(), "sftp_upload_" + System.currentTimeMillis());
                        //noinspection ResultOfMethodCallIgnored
                        stageDir.mkdirs();
                        for (Uri u : uris) {
                            String p = copyUriToDir(u, stageDir);
                            if (p != null) {
                                paths.add(p);
                            }
                        }
                        if (!paths.isEmpty()) {
                            try {
                                nativeOnSftpUploadPicked(paths.toArray(new String[0]));
                            } catch (UnsatisfiedLinkError ignored) {
                            }
                        }
                    }, "rshell-sftp-stage-files").start();
                }
            }
            return;
        }
        if (requestCode == REQUEST_PICK_SFTP_FOLDER) {
            if (resultCode == RESULT_OK && data != null && data.getData() != null) {
                final Uri treeUri = data.getData();
                new Thread(() -> {
                    try {
                        File stageRoot = new File(getCacheDir(), "sftp_upload_" + System.currentTimeMillis());
                        String folderName = queryDisplayName(treeUri);
                        if (folderName == null || folderName.isEmpty()) {
                            folderName = "folder";
                        }
                        File targetFolder = new File(stageRoot, sanitizeFileName(folderName, "folder"));
                        //noinspection ResultOfMethodCallIgnored
                        targetFolder.mkdirs();
                        String docId = DocumentsContract.getTreeDocumentId(treeUri);
                        copyDocumentTreeRecursive(treeUri, docId, targetFolder);
                        nativeOnSftpUploadPicked(new String[]{targetFolder.getAbsolutePath()});
                    } catch (UnsatisfiedLinkError ignored) {
                    } catch (Exception e) {
                        Log.e(TAG, "Failed to stage SFTP folder", e);
                    }
                }, "rshell-sftp-stage-dir").start();
            }
            return;
        }
        // === START: [2026-12-08] Обработка выбора/создания .rshell файла синхронизации через SAF ===
        if (requestCode == REQUEST_PICK_SYNC_FILE || requestCode == REQUEST_CREATE_SYNC_FILE) {
            if (resultCode == RESULT_OK && data != null && data.getData() != null) {
                Uri uri = data.getData();
                try {
                    int flags = Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION;
                    getContentResolver().takePersistableUriPermission(uri, flags);
                } catch (Exception ignored) {
                    try {
                        getContentResolver().takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION);
                    } catch (Exception ignored2) {
                    }
                }
                String name = queryDisplayName(uri);
                boolean writable = isUriWritable(uri);
                try {
                    nativeOnSyncUriPicked(uri.toString(), name != null ? name : "sync.rshell", writable);
                } catch (UnsatisfiedLinkError ignored) {
                }
            }
            return;
        }
        // === END: [2026-12-08] Обработка выбора/создания .rshell файла синхронизации через SAF ===
        super.onActivityResult(requestCode, resultCode, data);
    }

    private void copyDocumentTreeRecursive(Uri treeUri, String parentDocId, File outDir) {
        Uri childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId);
        Cursor c = null;
        try {
            c = getContentResolver().query(
                    childrenUri,
                    new String[]{
                            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                            DocumentsContract.Document.COLUMN_MIME_TYPE
                    },
                    null, null, null
            );
            if (c == null) {
                return;
            }
            while (c.moveToNext()) {
                String docId = c.getString(0);
                String name = sanitizeFileName(c.getString(1), "item");
                String mime = c.getString(2);
                if (DocumentsContract.Document.MIME_TYPE_DIR.equals(mime)) {
                    File sub = new File(outDir, name);
                    //noinspection ResultOfMethodCallIgnored
                    sub.mkdirs();
                    copyDocumentTreeRecursive(treeUri, docId, sub);
                } else {
                    Uri fileUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId);
                    copyUriToFile(fileUri, new File(outDir, name));
                }
            }
        } catch (Exception e) {
            Log.e(TAG, "copyDocumentTreeRecursive failed", e);
        } finally {
            if (c != null) {
                c.close();
            }
        }
    }

    private String queryDisplayName(Uri uri) {
        Cursor cursor = null;
        try {
            cursor = getContentResolver().query(
                    uri,
                    new String[]{OpenableColumns.DISPLAY_NAME},
                    null, null, null
            );
            if (cursor != null && cursor.moveToFirst()) {
                int idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (idx >= 0) {
                    return cursor.getString(idx);
                }
            }
        } catch (Exception ignored) {
        } finally {
            if (cursor != null) {
                cursor.close();
            }
        }
        return null;
    }

    private String sanitizeFileName(String raw, String fallback) {
        if (raw == null) {
            return fallback;
        }
        String cleaned = raw.replace('/', '_').replace('\\', '_').trim();
        if (cleaned.isEmpty() || cleaned.equals(".") || cleaned.equals("..")) {
            return fallback;
        }
        return cleaned;
    }

    private String copyUriToDir(Uri uri, File dir) {
        String name = sanitizeFileName(queryDisplayName(uri), "file_" + System.currentTimeMillis());
        File out = new File(dir, name);
        int idx = 1;
        while (out.exists()) {
            out = new File(dir, idx + "_" + name);
            idx++;
        }
        return copyUriToFile(uri, out) ? out.getAbsolutePath() : null;
    }

    private boolean copyUriToFile(Uri uri, File outFile) {
        try (InputStream in = getContentResolver().openInputStream(uri);
             FileOutputStream out = new FileOutputStream(outFile, false)) {
            if (in == null) {
                return false;
            }
            byte[] buf = new byte[16384];
            int n;
            while ((n = in.read(buf)) != -1) {
                out.write(buf, 0, n);
            }
            out.flush();
            return true;
        } catch (Exception e) {
            Log.e(TAG, "copyUriToFile failed", e);
            return false;
        }
    }

    private String copyKeyUriToPrivateStorage(Uri uri) {
        String displayName = queryDisplayName(uri);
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
        File tmpFile = new File(keysDir, safeName + ".tmp");

        try (InputStream in = getContentResolver().openInputStream(uri);
             FileOutputStream out = new FileOutputStream(tmpFile, false)) {
            if (in == null) {
                //noinspection ResultOfMethodCallIgnored
                tmpFile.delete();
                return null;
            }
            byte[] buf = new byte[8192];
            int total = 0;
            int n;
            while ((n = in.read(buf)) != -1) {
                total += n;
                if (total > MAX_KEY_FILE_BYTES) {
                    //noinspection ResultOfMethodCallIgnored
                    tmpFile.delete();
                    return null;
                }
                out.write(buf, 0, n);
            }
            out.flush();
        } catch (Exception e) {
            Log.e(TAG, "Failed to copy picked key file", e);
            //noinspection ResultOfMethodCallIgnored
            tmpFile.delete();
            return null;
        }

        tmpFile.setReadable(false, false);
        tmpFile.setReadable(true, true);
        tmpFile.setWritable(false, false);
        tmpFile.setWritable(true, true);
        tmpFile.setExecutable(false, false);
        if (!tmpFile.renameTo(outFile)) {
            //noinspection ResultOfMethodCallIgnored
            tmpFile.delete();
            return null;
        }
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
                        cm.setPrimaryClip(ClipData.newPlainText("Remote Shell", text != null ? text : ""));
                    }
                } catch (Exception ignored) {
                }
            }
        });
    }

    // === START: [2026-12-08] Методы SAF и Share для синхронизации настроек (облака, SMB-шары, проводник) ===
    public void openSyncFilePicker() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION
                        | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                        | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
                intent.setType("*/*");
                try {
                    startActivityForResult(intent, REQUEST_PICK_SYNC_FILE);
                } catch (Exception ignored) {
                }
            }
        });
    }

    public void createSyncFilePicker(final String suggestedName) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION
                        | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                        | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
                intent.setType("application/octet-stream");
                intent.putExtra(Intent.EXTRA_TITLE,
                        suggestedName != null && !suggestedName.isEmpty() ? suggestedName : "remote-shell-sync.rshell");
                try {
                    startActivityForResult(intent, REQUEST_CREATE_SYNC_FILE);
                } catch (Exception ignored) {
                }
            }
        });
    }

    public byte[] readSyncUriBytes(String uriString) {
        if (uriString == null || uriString.isEmpty()) {
            return null;
        }
        try (InputStream in = getContentResolver().openInputStream(Uri.parse(uriString))) {
            if (in == null) {
                return null;
            }
            java.io.ByteArrayOutputStream bos = new java.io.ByteArrayOutputStream();
            byte[] buf = new byte[16384];
            int n;
            while ((n = in.read(buf)) != -1) {
                bos.write(buf, 0, n);
            }
            return bos.toByteArray();
        } catch (Exception e) {
            Log.e(TAG, "readSyncUriBytes failed", e);
            return null;
        }
    }

    // === START: [2026-12-09] Проверка прав записи SAF URI и каскадная запись (wt -> w -> rw) ===
    private boolean isUriWritable(Uri uri) {
        if (uri == null) {
            return false;
        }
        try (android.database.Cursor cursor = getContentResolver().query(
                uri,
                new String[]{android.provider.DocumentsContract.Document.COLUMN_FLAGS},
                null,
                null,
                null)) {
            if (cursor != null && cursor.moveToFirst()) {
                int idx = cursor.getColumnIndex(android.provider.DocumentsContract.Document.COLUMN_FLAGS);
                if (idx >= 0 && !cursor.isNull(idx)) {
                    int flags = cursor.getInt(idx);
                    return (flags & android.provider.DocumentsContract.Document.FLAG_SUPPORTS_WRITE) != 0;
                }
            }
        } catch (Exception ignored) {
        }
        return true;
    }

    public String writeSyncUriBytes(String uriString, byte[] data) {
        if (uriString == null || uriString.isEmpty() || data == null) {
            return "Пустой URI или данные";
        }
        Uri uri = Uri.parse(uriString);
        String lastError = "Неизвестная ошибка записи";
        String[] modes = new String[]{"wt", "w"};
        for (String mode : modes) {
            try (java.io.OutputStream out = getContentResolver().openOutputStream(uri, mode)) {
                if (out != null) {
                    out.write(data);
                    out.flush();
                    return "ok";
                }
            } catch (Exception e) {
                lastError = mode + ": " + (e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName());
            }
        }
        try (android.os.ParcelFileDescriptor pfd = getContentResolver().openFileDescriptor(uri, "rw")) {
            if (pfd != null) {
                try (java.io.FileOutputStream fos = new java.io.FileOutputStream(pfd.getFileDescriptor())) {
                    fos.getChannel().truncate(0);
                    fos.write(data);
                    fos.flush();
                    return "ok";
                }
            }
        } catch (Exception e) {
            lastError = "rw: " + (e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName());
        }
        Log.e(TAG, "writeSyncUriBytes failed: " + lastError);
        return lastError;
    }
    // === END: [2026-12-09] Проверка прав записи SAF URI и каскадная запись (wt -> w -> rw) ===

    public void shareSyncFile(final String filePath) {
        if (filePath == null || filePath.isEmpty()) {
            return;
        }
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    File src = new File(filePath);
                    if (!src.exists()) {
                        return;
                    }
                    File shareDir = new File(getCacheDir(), "sync_share");
                    if (!shareDir.exists()) {
                        //noinspection ResultOfMethodCallIgnored
                        shareDir.mkdirs();
                    }
                    File dst = new File(shareDir, src.getName());
                    try (java.io.FileInputStream in = new java.io.FileInputStream(src);
                         FileOutputStream out = new FileOutputStream(dst, false)) {
                        byte[] buf = new byte[16384];
                        int n;
                        while ((n = in.read(buf)) != -1) {
                            out.write(buf, 0, n);
                        }
                    }
                    Uri uri = SyncFileProvider.uriForFile(dst);
                    Intent send = new Intent(Intent.ACTION_SEND);
                    send.setType("application/octet-stream");
                    send.putExtra(Intent.EXTRA_STREAM, uri);
                    send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                    startActivity(Intent.createChooser(send, "Поделиться настройками Remote Shell"));
                } catch (Exception e) {
                    Log.e(TAG, "shareSyncFile failed", e);
                }
            }
        });
    }
    // === END: [2026-12-08] Методы SAF и Share для синхронизации настроек (облака, SMB-шары, проводник) ===
}
// === END: [2026-12-01] MainActivity для Android (Heads-Up уведомления, ImeBridgeView, SAF пикер/SFTP, живой статус-бар, Esc) ===
