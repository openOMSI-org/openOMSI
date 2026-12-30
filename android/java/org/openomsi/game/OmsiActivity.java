package org.openomsi.game;

import android.Manifest;
import android.app.NativeActivity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.provider.Settings;
import android.view.DisplayCutout;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;

import java.io.File;
import java.io.FileInputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.Arrays;

/**
 * openOMSI's activity: the game itself is native code (libopenomsi_game.so, run by
 * NativeActivity). This adds only what NativeActivity lacks: the whole screen without the
 * system bars, the screen kept on while playing, access to the shared storage (where the
 * copy of OMSI 2 and the mods are), the vibration of the on-screen buttons, and installing
 * an update (the launcher downloads the APK from the GitHub release; the system's package
 * installer asks the player and replaces the app).
 */
public class OmsiActivity extends NativeActivity {
    private boolean askedStorage = false;

    /** The package installer's answer, polled by the native side (see android.rs):
     * 0 nothing, 1 asking the player, 2 installed, 3 cancelled, 4 failed, 5 waiting for
     * "Install unknown apps", 6 that refused. */
    private static volatile int installStatus = 0;
    private static volatile String installMessage = "";
    private static final String ACTION_INSTALLED = "org.openomsi.game.INSTALL_STATUS";
    private static final String EXTRA_INSTALL_TOKEN = "org.openomsi.game.INSTALL_TOKEN";
    private static final String INSTALL_PREFS = "install";
    /** An APK waiting for the "Install unknown apps" permission. */
    private String pendingApk = null;
    private boolean askedInstallPermission = false;
    /** What the camera cut-out takes of the window's edges, in pixels (left, top, right,
     *  bottom): the window reaches under it (LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES), so
     *  the controls and the menus keep out of it themselves (read by `safeInsets`). */
    private static volatile int[] cutout = new int[4];
    /** An APK waiting for the answer to "allow notifications" (see `installApk`). */
    private String apkAfterNotifications = null;
    /** Set while an update of ours is with the installer: the new app's `Updated` sees it. */
    private static final String KEY_UPDATING = "updating";
    /** The card the new app puts up, in the player's language (see `updateNotice`). */
    private static final String KEY_NOTICE = "notice";
    private static final int UPDATED_NOTICE = 1;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        if (Build.VERSION.SDK_INT >= 28) {
            // drawn beside a camera cut-out as well, the controls keep away from the edges
            WindowManager.LayoutParams lp = getWindow().getAttributes();
            lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            getWindow().setAttributes(lp);
            // (told again when the phone is turned over: the cut-out moves to the other side)
            getWindow().getDecorView().setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
                @Override
                public WindowInsets onApplyWindowInsets(View v, WindowInsets insets) {
                    readCutout(insets);
                    return v.onApplyWindowInsets(insets);
                }
            });
        }
        immersive();
        // (opened, by the card "Updated to ..." or by hand: the card has done its work)
        cancelUpdatedNotice(this);
        askForStorage();
        // the launcher page over the window (the desktop launcher's, see LauncherBridge)
        LauncherBridge.attach(this);
        LauncherBridge.watchPads(this);
    }

    @Override
    protected void onResume() {
        super.onResume();
        // back from "Install unknown apps"
        if (pendingApk != null && askedInstallPermission) {
            String apk = pendingApk;
            pendingApk = null;
            askedInstallPermission = false;
            if (Build.VERSION.SDK_INT < 26 || getPackageManager().canRequestPackageInstalls()) {
                startInstall(apk);
            } else {
                installStatus = 6;
            }
        }
    }

    static final int PICK_ARCHIVE = 3;

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == PICK_ARCHIVE) {
            LauncherBridge.picked(result == RESULT_OK && data != null ? data.getData() : null);
        }
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            immersive();
        }
    }

    private static void readCutout(WindowInsets insets) {
        if (Build.VERSION.SDK_INT < 28 || insets == null) {
            return;
        }
        DisplayCutout c = insets.getDisplayCutout();
        cutout = c == null ? new int[4] : new int[] {c.getSafeInsetLeft(), c.getSafeInsetTop(), c.getSafeInsetRight(), c.getSafeInsetBottom()};
    }

    /** The cut-out's insets (see `cutout`), 16 bits each: left in the lowest bits, then top,
     *  right and bottom, as `platform::unpack_insets` reads them. One call for the four (from
     *  the native side, any thread). */
    public long safeInsets() {
        int[] c = cutout;
        return edge(c[0]) | edge(c[1]) << 16 | edge(c[2]) << 32 | edge(c[3]) << 48;
    }

    private static long edge(int px) {
        return Math.max(0, Math.min(px, 0xffff)) & 0xffffL;
    }

    @SuppressWarnings("deprecation")
    private void immersive() {
        View decor = getWindow().getDecorView();
        decor.setSystemUiVisibility(View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                | View.SYSTEM_UI_FLAG_FULLSCREEN
                | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN);
    }

    /** Whether the app may read and write the shared storage (the OMSI 2 folder, the mods). */
    public boolean hasStorage() {
        if (Build.VERSION.SDK_INT >= 30) {
            return Environment.isExternalStorageManager();
        }
        return checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED;
    }

    /** The app's own folder in Android/data, "" when the storage is not there. */
    @SuppressWarnings("deprecation")
    public String contentFolder() {
        File dir = getExternalFilesDir(null);
        if (dir != null && !hasMap(dir)) {
            // an install from before the move keeps its OMSI 2 in Android/media; an empty or
            // half-copied OMSI 2 in Android/data must not hide it
            for (File old : getExternalMediaDirs()) {
                if (old != null && hasMap(old)) return old.getPath();
            }
        }
        return dir == null ? "" : dir.getPath();
    }

    /** Its OMSI 2 has at least one map (maps/<name>/global.cfg, any letter case like the game). */
    static boolean hasMap(File folder) {
        File maps = child(new File(folder, "OMSI 2"), "maps");
        File[] all = maps == null ? null : maps.listFiles();
        if (all == null) return false;
        for (File m : all) {
            File cfg = child(m, "global.cfg");
            if (cfg != null && cfg.isFile()) return true;
        }
        return false;
    }

    private static File child(File dir, String name) {
        File[] all = dir.listFiles();
        if (all == null) return null;
        for (File f : all) {
            if (f.getName().equalsIgnoreCase(name)) return f;
        }
        return null;
    }

    /** Not in the Google Play build (scripts/build-android.sh takes the permission out). */
    private boolean mayAskForStorage() {
        try {
            String[] asked = getPackageManager().getPackageInfo(getPackageName(), PackageManager.GET_PERMISSIONS).requestedPermissions;
            return asked != null && Arrays.asList(asked).contains(Manifest.permission.MANAGE_EXTERNAL_STORAGE);
        } catch (PackageManager.NameNotFoundException e) {
            return false;
        }
    }

    private void askForStorage() {
        if (askedStorage || !mayAskForStorage() || hasStorage()) {
            return;
        }
        askedStorage = true;
        if (Build.VERSION.SDK_INT >= 30) {
            // "All files access": OMSI 2 and its mods are thousands of files the game reads
            // by path, which only this permission allows
            try {
                Intent i = new Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:" + getPackageName()));
                startActivity(i);
            } catch (Exception e) {
                try {
                    startActivity(new Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION));
                } catch (Exception ignored) {
                }
            }
        } else {
            requestPermissions(new String[] {Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.WRITE_EXTERNAL_STORAGE}, 1);
        }
    }

    /** Ask for the microphone (voice chat), when it is not allowed yet: called from the native
     *  side when voice chat is first switched on. The microphone is used only while a talk
     *  key is held. */
    public void requestMicrophone() {
        if (Build.VERSION.SDK_INT >= 23 && checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    requestPermissions(new String[] {Manifest.permission.RECORD_AUDIO}, 2);
                }
            });
        }
    }

    /** A short buzz (called from the native side for the on-screen buttons). */
    @SuppressWarnings("deprecation")
    public void vibrate(int ms) {
        try {
            Vibrator v = (Vibrator) getSystemService(VIBRATOR_SERVICE);
            if (v == null || !v.hasVibrator()) {
                return;
            }
            if (Build.VERSION.SDK_INT >= 26) {
                v.vibrate(VibrationEffect.createOneShot(ms, VibrationEffect.DEFAULT_AMPLITUDE));
            } else {
                v.vibrate(ms);
            }
        } catch (Exception ignored) {
        }
    }

    public int getInstallStatus() {
        return installStatus;
    }

    public String getInstallMessage() {
        return installMessage;
    }

    /** The text of the card the updated app puts up, `{version}` standing for its version
     *  (called from the native side, in the player's language, before `installApk`). */
    public void updateNotice(String text) {
        getSharedPreferences(INSTALL_PREFS, MODE_PRIVATE).edit().putString(KEY_NOTICE, text).apply();
    }

    /** Install the update `path` (called from the native side, any thread). */
    public void installApk(final String path) {
        installStatus = 1;
        installMessage = "";
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                // The updated app cannot bring itself up: Android ends this process to replace
                // it, and the installer's answer may not start an activity from the
                // background (it is sent without that right since the BAL fixes in
                // PackageInstallerSession). What the new app may do is put up a card the player
                // taps (`Updated`), which on Android 13 and later needs this permission.
                if (Build.VERSION.SDK_INT >= 33
                        && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
                        && apkAfterNotifications == null) {
                    apkAfterNotifications = path;
                    requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, 3);
                    return;
                }
                startInstall(path);
            }
        });
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code == 3 && apkAfterNotifications != null) {
            // (allowed or not: the update goes on, without the card if refused)
            String apk = apkAfterNotifications;
            apkAfterNotifications = null;
            startInstall(apk);
        }
    }

    private void startInstall(String path) {
        if (Build.VERSION.SDK_INT >= 26 && !getPackageManager().canRequestPackageInstalls()) {
            // the player allows openOMSI to install apps first, then comes back here
            pendingApk = path;
            askedInstallPermission = true;
            installStatus = 5;
            try {
                startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + getPackageName())));
            } catch (Exception e) {
                pendingApk = null;
                installStatus = 6;
            }
            return;
        }
        PackageInstaller.Session session = null;
        boolean committed = false;
        try {
            PackageInstaller pi = getPackageManager().getPackageInstaller();
            PackageInstaller.SessionParams params = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            params.setAppPackageName(getPackageName());
            int id = pi.createSession(params);
            session = pi.openSession(id);
            File f = new File(path);
            InputStream in = new FileInputStream(f);
            OutputStream out = session.openWrite("openomsi.apk", 0, f.length());
            byte[] buf = new byte[1 << 16];
            int n;
            while ((n = in.read(buf)) > 0) {
                out.write(buf, 0, n);
            }
            session.fsync(out);
            out.close();
            in.close();
            // the answer goes to a receiver that is not exported: this activity is, and must not start an intent it was handed
            Intent answer = new Intent(this, InstallAnswer.class).setAction(ACTION_INSTALLED).putExtra(EXTRA_INSTALL_TOKEN, newInstallToken());
            int flags = PendingIntent.FLAG_UPDATE_CURRENT;
            if (Build.VERSION.SDK_INT >= 31) {
                flags |= PendingIntent.FLAG_MUTABLE;
            }
            PendingIntent pending = PendingIntent.getBroadcast(this, 7, answer, flags);
            getSharedPreferences(INSTALL_PREFS, MODE_PRIVATE).edit().putBoolean(KEY_UPDATING, true).commit();
            session.commit(pending.getIntentSender());
            committed = true;
            session.close();
            installStatus = 1;
        } catch (Exception e) {
            if (!committed) {
                // no update started: a later install of another kind gets no "Updated" card
                getSharedPreferences(INSTALL_PREFS, MODE_PRIVATE).edit().remove(KEY_UPDATING).remove("token").commit();
            }
            if (session != null) {
                session.abandon();
            }
            installMessage = String.valueOf(e.getMessage());
            installStatus = 4;
        }
    }

    private String newInstallToken() {
        byte[] b = new byte[16];
        new SecureRandom().nextBytes(b);
        StringBuilder t = new StringBuilder();
        for (byte x : b) {
            t.append(String.format("%02x", x & 0xff));
        }
        String token = t.toString();
        getSharedPreferences(INSTALL_PREFS, MODE_PRIVATE).edit().putString("token", token).commit();
        return token;
    }

    private static boolean isOurInstallAnswer(Context c, Intent intent) {
        try {
            String want = c.getSharedPreferences(INSTALL_PREFS, Context.MODE_PRIVATE).getString("token", null);
            String got = intent.getStringExtra(EXTRA_INSTALL_TOKEN);
            return want != null && got != null && MessageDigest.isEqual(want.getBytes(), got.getBytes());
        } catch (RuntimeException e) {
            return false;
        }
    }

    /** The package installer's answer to the update's commit. */
    public static final class InstallAnswer extends BroadcastReceiver {
        @Override
        public void onReceive(Context c, Intent intent) {
            if (intent != null && ACTION_INSTALLED.equals(intent.getAction())) {
                installResult(c, intent);
            }
        }
    }

    @SuppressWarnings("deprecation")
    private static void installResult(Context c, Intent intent) {
        if (!isOurInstallAnswer(c, intent)) {
            return;
        }
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status != PackageInstaller.STATUS_PENDING_USER_ACTION) {
            SharedPreferences.Editor e = c.getSharedPreferences(INSTALL_PREFS, Context.MODE_PRIVATE).edit().remove("token");
            // (not updated: no card for the next install of another kind)
            if (status != PackageInstaller.STATUS_SUCCESS) {
                e.remove(KEY_UPDATING);
            }
            e.apply();
        }
        switch (status) {
            case PackageInstaller.STATUS_PENDING_USER_ACTION: {
                // the system's "Do you want to update this app?"
                Intent confirm = (Intent) intent.getParcelableExtra(Intent.EXTRA_INTENT);
                if (confirm != null) {
                    confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    confirm.removeFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                            | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION);
                    try {
                        c.startActivity(confirm);
                        installStatus = 1;
                    } catch (Exception e) {
                        installMessage = String.valueOf(e.getMessage());
                        installStatus = 4;
                    }
                }
                break;
            }
            case PackageInstaller.STATUS_SUCCESS:
                installStatus = 2;
                break;
            case PackageInstaller.STATUS_FAILURE_ABORTED:
                installStatus = 3;
                break;
            case PackageInstaller.STATUS_FAILURE_CONFLICT:
            case PackageInstaller.STATUS_FAILURE_INCOMPATIBLE:
                // signed with another key than the installed app (a build of one's own)
                installMessage = "this openOMSI was installed from a build with another signature than the GitHub releases. Uninstall it once and install the APK from github.com/openOMSI-org/openOMSI - updates work from then on.";
                installStatus = 4;
                break;
            default: {
                String msg = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
                installMessage = msg != null ? msg : ("status " + status);
                installStatus = 4;
            }
        }
    }

    /** A web page in the browser (the release on GitHub). */
    public void openUrl(String url) {
        try {
            Intent i = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
            i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(i);
        } catch (Exception ignored) {
        }
    }

    static void cancelUpdatedNotice(Context c) {
        try {
            NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm != null) {
                nm.cancel(UPDATED_NOTICE);
            }
        } catch (Exception ignored) {
        }
    }

    /**
     * The new app, just installed over the old one (`MY_PACKAGE_REPLACED`, which the system
     * sends the replaced package itself). After an update of ours it starts the game again
     * where Android lets it (before Android 10), and puts up a card "Updated to openOMSI
     * x.y.z" that opens it with a tap: since Android 10 an app that is not on screen may not
     * open its window by itself, and the update had ended the one the player was looking at.
     */
    public static final class Updated extends BroadcastReceiver {
        @Override
        public void onReceive(Context c, Intent intent) {
            if (intent == null || !Intent.ACTION_MY_PACKAGE_REPLACED.equals(intent.getAction())) {
                return;
            }
            SharedPreferences prefs = c.getSharedPreferences(INSTALL_PREFS, Context.MODE_PRIVATE);
            if (!prefs.getBoolean(KEY_UPDATING, false)) {
                // (installed some other way - a store, adb: nobody is waiting for it)
                return;
            }
            String notice = prefs.getString(KEY_NOTICE, null);
            prefs.edit().remove(KEY_UPDATING).apply();
            Intent open = new Intent(c, OmsiActivity.class)
                    .setAction(Intent.ACTION_MAIN)
                    .addCategory(Intent.CATEGORY_LAUNCHER)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            if (Build.VERSION.SDK_INT < 29) {
                try {
                    c.startActivity(open);
                    return;
                } catch (Exception ignored) {
                }
            }
            String version = "";
            try {
                version = c.getPackageManager().getPackageInfo(c.getPackageName(), 0).versionName;
            } catch (Exception ignored) {
            }
            String text = (notice != null && notice.contains("{version}") ? notice : "Updated to openOMSI {version}").replace("{version}", version == null ? "" : version);
            try {
                NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
                if (nm == null) {
                    return;
                }
                String channel = "updates";
                nm.createNotificationChannel(new NotificationChannel(channel, "openOMSI", NotificationManager.IMPORTANCE_HIGH));
                int flags = PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE;
                PendingIntent tap = PendingIntent.getActivity(c, 8, open, flags);
                Notification n = new Notification.Builder(c, channel)
                        .setSmallIcon(c.getApplicationInfo().icon)
                        .setContentTitle(text)
                        .setContentIntent(tap)
                        .setAutoCancel(true)
                        .build();
                nm.notify(UPDATED_NOTICE, n);
            } catch (Exception ignored) {
                // (no permission for cards: the player opens openOMSI from the home screen)
            }
        }
    }
}
