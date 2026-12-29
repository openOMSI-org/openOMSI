package org.openomsi.game;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;

/** Run by android/tests/run.sh. */
public final class PickedArchiveTest {
    public static void main(String[] args) throws Exception {
        for (String n : new String[] {"a.zip", "A.ZIP", "b.7z", "c d.Rar"}) check(PickedArchive.isArchive(n), n);
        for (String n : new String[] {"a.pdf", "zip", "a.zip.part", ""}) check(!PickedArchive.isArchive(n), n);

        File mods = Files.createTempDirectory("picked").toFile();
        File picked = new File(mods, ".picked");
        byte[] data = new byte[(1 << 20) + 7];
        data[1 << 20] = 5;
        File first = PickedArchive.copy(new ByteArrayInputStream(data), "Bus é.zip", mods, 42);
        check(first.getName().equals("Bus é.zip"), "the name stays");
        check(java.util.Arrays.equals(Files.readAllBytes(first.toPath()), data), "every byte");
        check(first.getParentFile().getName().startsWith("42-"), "the process is in the folder's name");
        File again = PickedArchive.copy(new ByteArrayInputStream(data), "Bus é.zip", mods, 42);
        check(!again.equals(first), "the same archive twice");
        File outside = PickedArchive.copy(new ByteArrayInputStream(data), "../../x.zip", mods, 42);
        check(outside.getParentFile().getParentFile().equals(picked), "a name cannot leave the folder");

        int before = picked.list().length;
        try {
            PickedArchive.copy(new InputStream() {
                @Override
                public int read() throws IOException {
                    throw new IOException("gone");
                }
            }, "a.zip", mods, 42);
            check(false, "a failed read was taken for a copy");
        } catch (IOException expected) {
        }
        check(picked.list().length == before, "a failed copy leaves nothing");
        System.out.println("PickedArchive: ok");
    }

    private static void check(boolean ok, String what) {
        if (!ok) throw new AssertionError(what);
    }
}
