package ai.storyteller.lightcraft;

import android.app.Activity;
import android.app.AlertDialog;
import android.util.Log;
import android.view.WindowManager;
import android.widget.EditText;
import android.widget.FrameLayout;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;

/**
 * A one-line text box in a system dialog (the watermark text): the egui UI has no soft keyboard
 * of its own on Android. The answer travels through a file (as the picker manifest does), so the
 * JNI surface stays at plain calls: Rust polls {@link #isDone()} and reads the file when it is
 * there (absent = cancelled).
 */
final class TextPrompt {
    private static final String TAG = "LightCraftText";
    static final String RESULT = "text-prompt.txt";
    private static volatile boolean done = true;

    private TextPrompt() {}

    static void ask(Activity activity, String title, String initial) {
        File out = new File(activity.getFilesDir(), RESULT);
        if (out.exists() && !out.delete()) {
            Log.w(TAG, "cannot delete " + out);
        }
        done = false;
        activity.runOnUiThread(() -> {
            try {
                EditText input = new EditText(activity);
                input.setSingleLine(true);
                input.setText(initial);
                input.setSelectAllOnFocus(true);
                int pad = (int) (22 * activity.getResources().getDisplayMetrics().density);
                FrameLayout box = new FrameLayout(activity);
                box.setPadding(pad, pad / 2, pad, 0);
                box.addView(input);
                AlertDialog dialog = new AlertDialog.Builder(activity)
                        .setTitle(title)
                        .setView(box)
                        .setPositiveButton("OK", (d, w) -> write(out, input.getText().toString()))
                        .setNegativeButton("Batal", null)
                        .create();
                dialog.setOnDismissListener(d -> done = true);
                dialog.setOnShowListener(d -> {
                    input.requestFocus();
                    if (dialog.getWindow() != null) {
                        dialog.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
                    }
                });
                dialog.show();
            } catch (RuntimeException e) {
                Log.w(TAG, "text dialog failed: " + e);
                done = true;
            }
        });
    }

    static boolean isDone() {
        return done;
    }

    private static void write(File out, String text) {
        try (FileOutputStream s = new FileOutputStream(out)) {
            s.write(text.getBytes(StandardCharsets.UTF_8));
        } catch (Exception e) {
            Log.w(TAG, "cannot write " + out + ": " + e);
        }
    }
}
