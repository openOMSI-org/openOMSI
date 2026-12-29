package org.openomsi.game;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/** The launcher's own copy of an archive chosen in Android's file picker, deleted once it is installed (`install::PICKED`). */
final class PickedArchive {
    /** Left free on the storage, as the installer does. */
    static final long MARGIN = 512L << 20;

    static final class NoRoom extends IOException {
        final long needed;

        NoRoom(long needed) {
            super("no room");
            this.needed = needed;
        }
    }

    private PickedArchive() {}

    /** The name the file's app `given`, else the end of its address; short enough for a file system. */
    static String name(String given, String address) {
        String name = given != null ? given : address != null ? address.substring(address.lastIndexOf('/') + 1) : "archive";
        name = name.replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]", "_");
        int dot = isArchive(name) ? name.lastIndexOf('.') : name.length();
        String stem = name.substring(0, dot);
        while (stem.getBytes(StandardCharsets.UTF_8).length > 200) stem = stem.substring(0, stem.offsetByCodePoints(stem.length(), -1));
        return stem + name.substring(dot);
    }

    static boolean isArchive(String name) {
        return name.toLowerCase(java.util.Locale.ROOT).matches("(?s).*\\.(zip|7z|rar)");
    }

    /** `name` as from {@link #name}; the size an app tells may be missing or wrong, so the room is looked at all along. */
    static File copy(InputStream in, String name, File mods, long process, long margin) throws IOException {
        File dir = new File(mods, ".picked/" + process + "-" + System.nanoTime());
        if (!dir.mkdirs()) throw new IOException("cannot create " + dir);
        File out = new File(dir, name);
        try (FileOutputStream to = new FileOutputStream(out)) {
            byte[] part = new byte[1 << 20];
            for (int n; (n = in.read(part)) > 0; ) {
                if (dir.getUsableSpace() < margin) throw new NoRoom(out.length() + margin);
                to.write(part, 0, n);
            }
        } catch (IOException | RuntimeException e) {
            out.delete();
            dir.delete();
            throw e;
        }
        return out;
    }
}
