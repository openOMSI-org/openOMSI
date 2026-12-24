package org.openomsi.game;

import android.content.Context;

import com.google.android.gms.tasks.Tasks;
import com.google.android.play.core.appupdate.AppUpdateManagerFactory;
import com.google.android.play.core.install.model.UpdateAvailability;

import java.util.concurrent.TimeUnit;

/** Only in the Google Play build (scripts/build-android.sh play). */
public final class PlayUpdate {
    private PlayUpdate() {}

    public static boolean available(Context c) throws Exception {
        return Tasks.await(AppUpdateManagerFactory.create(c).getAppUpdateInfo(), 30, TimeUnit.SECONDS)
                .updateAvailability() == UpdateAvailability.UPDATE_AVAILABLE;
    }
}
