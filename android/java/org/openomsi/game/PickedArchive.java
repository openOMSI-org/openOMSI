package org.openomsi.game;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;

/** The launcher's own copy of an archive chosen in Android's file picker, deleted once it is installed (`install::PICKED`). */
final class PickedArchive {
    /** Left free on the storage, as the installer does. */
    static final long MARGIN = 512L << 20;

    private PickedArchive() {}

    static boolean isArchive(String name) {
        return name.toLowerCase(java.util.Locale.ROOT).matches("(?s).*\\.(zip|7z|rar)");
    }

    static File copy(InputStream in, String name, File mods, long process) throws IOException {
        File dir = new File(mods, ".picked/" + process + "-" + System.nanoTime());
        if (!dir.mkdirs()) throw new IOException("cannot create " + dir);
        File out = new File(dir, name.replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]", "_"));
        try (FileOutputStream to = new FileOutputStream(out)) {
            byte[] part = new byte[1 << 20];
            for (int n; (n = in.read(part)) > 0; ) to.write(part, 0, n);
        } catch (IOException | RuntimeException e) {
            out.delete();
            dir.delete();
            throw e;
        }
        return out;
    }
}
