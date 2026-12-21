package ai.storyteller.lightcraft;

import android.app.Activity;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import android.util.Log;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.OutputStreamWriter;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Storage Access Framework bridge: LightCraft's engine works with real file paths, so
 *
 * <ul>
 *   <li><b>import</b>: a picked document is copied into the app's own files directory before the
 *       import runs;</li>
 *   <li><b>export</b>: the engine writes to a scratch path in the app's export directory and the
 *       finished file is published to the location the user chose with {@code ACTION_CREATE_DOCUMENT}.</li>
 * </ul>
 *
 * <p>Called from Rust ({@code src/saf.rs}) on background threads. The pickers are posted to the UI
 * thread here and the Rust side polls the {@code is*} methods; results travel through the
 * filesystem (a manifest file) rather than JNI marshalling.
 */
public final class SafBridge {
    public static final int REQUEST_CODE = 0x5AF;
    public static final int REQUEST_SAVE = 0x5B0;
    private static final String TAG = "SafBridge";
    private static final String SUBDIR = "import";
    private static final String MANIFEST = "import-manifest.txt";

    private static volatile String destDir;
    private static volatile String manifestPath;
    private static volatile boolean done = true;
    private static final List<String> picked = Collections.synchronizedList(new ArrayList<String>());

    private static volatile boolean saveDone = true;
    private static volatile String saveUri;

    private SafBridge() {}

    // ---------------------------------------------------------------- import

    /** Open the document picker (multiple selection). Returns immediately; poll {@link #isDone}. */
    public static void pickMedia(Activity activity) {
        File dir = new File(activity.getFilesDir(), SUBDIR);
        if (!dir.exists() && !dir.mkdirs()) {
            Log.w(TAG, "cannot create " + dir);
        }
        destDir = dir.getAbsolutePath();
        manifestPath = new File(activity.getFilesDir(), MANIFEST).getAbsolutePath();
        picked.clear();
        done = false;
        activity.runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("*/*");
            // Without an explicit list some pickers (vivo's, for one) only show documents, hiding
            // the very media the app is for.
            // Photos: JPEG/PNG/TIFF/WebP (image/*), raw files (application/octet-stream,
            // image/x-adobe-dng) and LightCraft's own preset/curve files, which pickers report as
            // either octet-stream or a vendor type.
            intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                "image/*", "application/octet-stream", "image/x-adobe-dng",
                "application/xml", "text/xml", "application/zip"});
            intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
            try {
                activity.startActivityForResult(intent, REQUEST_CODE);
            } catch (Exception e) {
                Log.w(TAG, "picker failed: " + e);
                writeManifest();
                done = true;
            }
        });
    }

    public static boolean isDone() {
        return done;
    }

    /** The files copied in so far; clears the list. */
    public static String[] takePickedPaths() {
        synchronized (picked) {
            String[] out = picked.toArray(new String[0]);
            picked.clear();
            return out;
        }
    }

    // ---------------------------------------------------------------- export

    /** Where the user wants an export to land ({@code ACTION_CREATE_DOCUMENT}). */
    public static void pickSave(Activity activity, String title) {
        saveUri = null;
        saveDone = false;
        activity.runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            // A real type lets the picker handle a name that is already taken (it offers a new
            // one); "*/*" left some pickers failing on it. A saved photo gets the time in its
            // suggested name, so saving the same photo again does not collide in the first place.
            String mime = mimeOf(title);
            intent.setType(mime);
            intent.putExtra(Intent.EXTRA_TITLE, mime.startsWith("image/") ? stamped(title) : title);
            try {
                activity.startActivityForResult(intent, REQUEST_SAVE);
            } catch (Exception e) {
                Log.w(TAG, "save picker failed: " + e);
                saveDone = true;
            }
        });
    }

    /** A short system notice (whether a save went in). */
    private static void notify(Activity activity, String text) {
        activity.runOnUiThread(() -> android.widget.Toast.makeText(activity, text, android.widget.Toast.LENGTH_SHORT).show());
    }

    /** The type of a file by its extension (anything unknown: any type). */
    static String mimeOf(String name) {
        String n = name.toLowerCase(java.util.Locale.ROOT);
        if (n.endsWith(".jpg") || n.endsWith(".jpeg")) return "image/jpeg";
        if (n.endsWith(".png")) return "image/png";
        if (n.endsWith(".tif") || n.endsWith(".tiff")) return "image/tiff";
        if (n.endsWith(".webp")) return "image/webp";
        return "*/*";
    }

    /** {@code name.jpg} as {@code name_20261217_051230.jpg} (local time). */
    static String stamped(String name) {
        String time = new java.text.SimpleDateFormat("yyyyMMdd_HHmmss", java.util.Locale.ROOT).format(new java.util.Date());
        int dot = name.lastIndexOf('.');
        return dot > 0 ? name.substring(0, dot) + "_" + time + name.substring(dot) : name + "_" + time;
    }

    /** The chosen document for writing, emptied first ("wt"); a provider without "wt" gets "w". */
    private static OutputStream openTruncated(Activity activity, Uri uri) throws java.io.FileNotFoundException {
        try {
            return activity.getContentResolver().openOutputStream(uri, "wt");
        } catch (IllegalArgumentException | java.io.FileNotFoundException | UnsupportedOperationException e) {
            Log.i(TAG, "\"wt\" refused (" + e + "), writing with \"w\"");
            return activity.getContentResolver().openOutputStream(uri, "w");
        }
    }

    public static boolean isSaveDone() {
        return saveDone;
    }

    public static boolean hasSaveUri() {
        return saveUri != null;
    }

    /**
     * Copy the finished file at {@code srcPath} into the location the user chose. Returns true when
     * the bytes are in place (the URI is spent either way).
     */
    public static boolean publish(Activity activity, String srcPath) {
        String uri = saveUri;
        saveUri = null;
        if (uri == null) {
            return false;
        }
        try (InputStream in = new java.io.FileInputStream(srcPath);
             OutputStream out = openTruncated(activity, Uri.parse(uri))) {
            if (out == null) {
                Log.w(TAG, "no output stream for " + uri);
                return false;
            }
            byte[] buffer = new byte[1 << 16];
            int read;
            while ((read = in.read(buffer)) > 0) {
                out.write(buffer, 0, read);
            }
            Log.i(TAG, "published " + srcPath + " -> " + uri);
            notify(activity, "Tersimpan");
            return true;
        } catch (Exception e) {
            Log.w(TAG, "publish failed: " + e);
            notify(activity, "Gagal menyimpan: " + e.getMessage());
            return false;
        }
    }

    // ---------------------------------------------------------------- handed over

    /** Where photos handed over by another app are listed for the Rust side (written whole, then renamed). */
    private static final String HANDED = "dibuka-manifest.txt";

    /**
     * Photos another app handed over ("Open with" / "Share" from a gallery): copied into the app's
     * own import folder off the UI thread, then listed in {@code dibuka-manifest.txt}, which the
     * Rust side watches, imports and opens.
     */
    @SuppressWarnings("deprecation")
    public static void receive(Activity activity, Intent intent) {
        if (intent == null || intent.getAction() == null) {
            return;
        }
        List<Uri> uris = new ArrayList<>();
        String action = intent.getAction();
        if (Intent.ACTION_VIEW.equals(action) || Intent.ACTION_EDIT.equals(action)) {
            if (intent.getData() != null) uris.add(intent.getData());
        } else if (Intent.ACTION_SEND.equals(action)) {
            Uri uri = intent.getParcelableExtra(Intent.EXTRA_STREAM); // the typed form is API 33+
            if (uri != null) uris.add(uri);
        } else if (Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            ArrayList<Uri> list = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (list != null) uris.addAll(list);
        }
        if (intent.getClipData() != null && uris.isEmpty()) {
            for (int i = 0; i < intent.getClipData().getItemCount(); i++) {
                Uri uri = intent.getClipData().getItemAt(i).getUri();
                if (uri != null) uris.add(uri);
            }
        }
        if (uris.isEmpty()) {
            return;
        }
        Log.i(TAG, "handed over: " + uris.size() + " file(s) by " + action);
        File dir = new File(activity.getFilesDir(), SUBDIR);
        if (!dir.exists() && !dir.mkdirs()) {
            Log.w(TAG, "cannot create " + dir);
        }
        new Thread(() -> {
            List<String> paths = new ArrayList<>();
            for (Uri uri : uris) {
                String path = copyTo(activity, uri, dir.getAbsolutePath());
                if (path != null) paths.add(path);
            }
            if (paths.isEmpty()) {
                notify(activity, "Foto tidak bisa dibuka");
                return;
            }
            File list = new File(activity.getFilesDir(), HANDED);
            File part = new File(activity.getFilesDir(), HANDED + ".part");
            synchronized (SafBridge.class) {
                // an earlier list the app has not read yet is kept: append to it
                StringBuilder text = new StringBuilder();
                if (list.exists()) {
                    try {
                        text.append(new String(java.nio.file.Files.readAllBytes(list.toPath()), StandardCharsets.UTF_8));
                    } catch (Exception e) {
                        Log.w(TAG, "cannot read " + list + ": " + e);
                    }
                }
                for (String path : paths) text.append(path).append('\n');
                try (Writer out = new OutputStreamWriter(new FileOutputStream(part), StandardCharsets.UTF_8)) {
                    out.write(text.toString());
                } catch (Exception e) {
                    Log.w(TAG, "handed list write failed: " + e);
                    return;
                }
                if (!part.renameTo(list)) Log.w(TAG, "cannot rename " + part);
            }
        }, "rona-dibuka").start();
    }

    // ---------------------------------------------------------------- links

    /** Open an https URL in whatever handles it (Help / About buttons). */
    public static boolean openUrl(Activity activity, String url) {
        if (!url.startsWith("https://")) {
            return false;
        }
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
            activity.runOnUiThread(() -> {
                try {
                    activity.startActivity(intent);
                } catch (Exception e) {
                    Log.w(TAG, "cannot open " + url + ": " + e);
                }
            });
            return true;
        } catch (Exception e) {
            Log.w(TAG, "cannot open " + url + ": " + e);
            return false;
        }
    }

    // ---------------------------------------------------------------- results

    /** Called from {@code MainActivity.onActivityResult} for both request codes. */
    public static void onResult(Activity activity, int requestCode, Intent data) {
        if (requestCode == REQUEST_SAVE) {
            saveUri = data == null || data.getData() == null ? null : data.getData().toString();
            saveDone = true;
            Log.i(TAG, "save destination: " + saveUri);
            return;
        }
        try {
            if (data == null || destDir == null) {
                return;
            }
            List<Uri> uris = new ArrayList<>();
            if (data.getClipData() != null) {
                for (int i = 0; i < data.getClipData().getItemCount(); i++) {
                    uris.add(data.getClipData().getItemAt(i).getUri());
                }
            } else if (data.getData() != null) {
                uris.add(data.getData());
            }
            for (Uri uri : uris) {
                String path = copyTo(activity, uri, destDir);
                if (path != null) {
                    picked.add(path);
                }
            }
        } catch (Exception e) {
            Log.w(TAG, "import failed: " + e);
        } finally {
            writeManifest();
            done = true;
        }
    }

    /** The Rust side reads this file; one picked path per line. */
    private static void writeManifest() {
        String path = manifestPath;
        if (path == null) {
            return;
        }
        try (Writer out = new OutputStreamWriter(new FileOutputStream(path), StandardCharsets.UTF_8)) {
            synchronized (picked) {
                for (String entry : picked) {
                    out.write(entry);
                    out.write('\n');
                }
            }
        } catch (Exception e) {
            Log.w(TAG, "manifest write failed: " + e);
        }
    }

    private static String copyTo(Activity activity, Uri uri, String dir) {
        try {
            String name = displayName(activity, uri);
            File out = new File(dir, name);
            for (int n = 1; out.exists(); n++) {
                out = new File(dir, n + "_" + name);
            }
            try (InputStream in = activity.getContentResolver().openInputStream(uri);
                 FileOutputStream sink = new FileOutputStream(out)) {
                if (in == null) {
                    return null;
                }
                byte[] buffer = new byte[1 << 16];
                int read;
                while ((read = in.read(buffer)) > 0) {
                    sink.write(buffer, 0, read);
                }
            }
            Log.i(TAG, "copied " + uri + " -> " + out.getAbsolutePath());
            return out.getAbsolutePath();
        } catch (Exception e) {
            Log.w(TAG, "copy failed for " + uri + ": " + e);
            return null;
        }
    }

    private static String displayName(Activity activity, Uri uri) {
        try (Cursor cursor = activity.getContentResolver().query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                String name = cursor.getString(0);
                if (name != null && !name.isEmpty()) {
                    return name;
                }
            }
        } catch (Exception e) {
            Log.w(TAG, "display name lookup failed: " + e);
        }
        String fallback = uri.getLastPathSegment();
        return fallback == null ? "imported.bin" : fallback.replace('/', '_');
    }
}
