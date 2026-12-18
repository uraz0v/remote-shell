// === START: [2026-12-08] ContentProvider для безопасного шаринга .rshell файла синхронизации ===
package com.remoteshell.app;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.FileNotFoundException;

public class SyncFileProvider extends ContentProvider {
    private static final String AUTHORITY = "com.remoteshell.app.fileprovider";

    public static Uri uriForFile(File file) {
        return new Uri.Builder()
                .scheme("content")
                .authority(AUTHORITY)
                .appendPath("sync")
                .appendPath(file.getName())
                .build();
    }

// === START: [2026-12-18] Поддержка раздачи APK-обновлений через SyncFileProvider ===
    public static Uri apkUriForFile(File file) {
        return new Uri.Builder()
                .scheme("content")
                .authority(AUTHORITY)
                .appendPath("apk")
                .appendPath(file.getName())
                .build();
    }

    private File resolveFile(Uri uri) {
        java.util.List<String> segs = uri.getPathSegments();
        if (segs == null || segs.isEmpty()) {
            return null;
        }
        String name = uri.getLastPathSegment();
        if (name == null || name.isEmpty() || name.contains("/") || name.contains("\\") || name.equals("..")) {
            return null;
        }
        if (getContext() == null) {
            return null;
        }
        String subDir = "apk".equals(segs.get(0)) ? "apk_updates" : "sync_share";
        File dir = new File(getContext().getCacheDir(), subDir);
        return new File(dir, name);
    }
// === END: [2026-12-18] Поддержка раздачи APK-обновлений через SyncFileProvider ===

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] selectionArgs, String sortOrder) {
        File file = resolveFile(uri);
        if (file == null || !file.exists()) {
            return null;
        }
        String[] cols = projection != null
                ? projection
                : new String[]{OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
        MatrixCursor cursor = new MatrixCursor(cols, 1);
        Object[] row = new Object[cols.length];
        for (int i = 0; i < cols.length; i++) {
            if (OpenableColumns.DISPLAY_NAME.equals(cols[i])) {
                row[i] = file.getName();
            } else if (OpenableColumns.SIZE.equals(cols[i])) {
                row[i] = file.length();
            } else {
                row[i] = null;
            }
        }
        cursor.addRow(row);
        return cursor;
    }

    @Override
    public String getType(Uri uri) {
        String name = uri.getLastPathSegment();
        if (name != null && name.toLowerCase(java.util.Locale.ROOT).endsWith(".apk")) {
            return "application/vnd.android.package-archive";
        }
        return "application/octet-stream";
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        File file = resolveFile(uri);
        if (file == null || !file.exists()) {
            throw new FileNotFoundException("File not found");
        }
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        return null;
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        return 0;
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        return 0;
    }
}
// === END: [2026-12-08] ContentProvider для безопасного шаринга .rshell файла синхронизации ===
