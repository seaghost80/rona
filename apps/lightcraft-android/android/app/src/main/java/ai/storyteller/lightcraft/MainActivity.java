package ai.storyteller.lightcraft;

import com.google.androidgamesdk.GameActivity;

import android.content.Intent;
import android.os.Bundle;

public class MainActivity extends GameActivity {

    static {
        // Loads the Rust cdylib (the AndroidManifest's android.app.lib_name=main).
        System.loadLibrary("main");
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        // Opened from a gallery ("Open with Rona" / "Share"): a recreated activity already took its
        // intent the first time.
        if (savedInstanceState == null) {
            SafBridge.receive(this, getIntent());
        }
    }

    /** Rona is singleTask: a photo opened from a gallery while Rona runs arrives here. */
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        SafBridge.receive(this, intent);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == SafBridge.REQUEST_CODE || requestCode == SafBridge.REQUEST_SAVE) {
            SafBridge.onResult(this, requestCode, resultCode == RESULT_OK ? data : null);
        }
    }

    /**
     * Rust calls these instance methods: calling a method on an object we already hold needs no
     * class lookup, which a natively attached thread cannot do for application classes (the JNI
     * spec gives it the system class loader). Bulk data travels through a manifest file, not JNI.
     */
    public void safPickMedia() {
        SafBridge.pickMedia(this);
    }

    /** Whether the import picker and the copy are finished. */
    public boolean safIsDone() {
        return SafBridge.isDone();
    }

    /** Open the "where should this be saved?" picker. */
    public void safPickSave(String title) {
        SafBridge.pickSave(this, title);
    }

    public boolean safSaveDone() {
        return SafBridge.isSaveDone();
    }

    public boolean safHasSaveUri() {
        return SafBridge.hasSaveUri();
    }

    /** Copy a finished file to the chosen destination. */
    public boolean safPublish(String path) {
        return SafBridge.publish(this, path);
    }

    /** Ask for one line of text (the watermark); the answer lands in filesDir/text-prompt.txt. */
    public void askText(String title, String initial) {
        TextPrompt.ask(this, title, initial);
    }

    public boolean askTextDone() {
        return TextPrompt.isDone();
    }

    /**
     * The native loop has ended (Keluar): close this activity and its task, then end the process
     * so the next launch starts a fresh native loop instead of resuming a dead screen.
     */
    public void keluar() {
        runOnUiThread(() -> {
            finishAndRemoveTask();
            new android.os.Handler(android.os.Looper.getMainLooper())
                    .postDelayed(() -> android.os.Process.killProcess(android.os.Process.myPid()), 300);
        });
    }

    /** Open an https link (Help / About buttons) in the browser. */
    public boolean safOpenUrl(String url) {
        return SafBridge.openUrl(this, url);
    }
}
