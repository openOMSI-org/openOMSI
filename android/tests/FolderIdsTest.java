package org.openomsi.game;

import java.io.File;
import java.io.FileNotFoundException;
import java.nio.file.Files;

/** Run by android/tests/run.sh. */
public final class FolderIdsTest {
    public static void main(String[] args) throws Exception {
        File root = Files.createTempDirectory("folder-ids").toFile();
        File top = new File(root, "files");
        for (String d : new String[] {"files/allowed/sub", "files/allowed2", "files/sibling", "files2"}) {
            check(new File(root, d).mkdirs(), d);
        }
        for (String f : new String[] {"files/allowed/sub/a.cfg", "files/allowed2/b.cfg", "files/sibling/c.cfg", "files2/d.cfg"}) {
            check(new File(root, f).createNewFile(), f);
        }
        Files.createSymbolicLink(new File(top, "allowed/link").toPath(), new File(top, "sibling").toPath());
        FolderIds ids = new FolderIds(top);

        check(ids.isChild("/allowed", "/allowed/sub/a.cfg"), "a file below the folder");
        check(ids.isChild("/allowed", "/allowed/sub/../sub/a.cfg"), "a way round that stays inside");
        check(ids.isChild("/", "/sibling/c.cfg"), "everything is below the top");
        check(!ids.isChild("/allowed", "/allowed/../sibling/c.cfg"), ".. to a sibling");
        check(!ids.isChild("/allowed", "/allowed/.."), ".. to the parent");
        check(!ids.isChild("/allowed", "/allowed2/b.cfg"), "a sibling with the same prefix");
        check(!ids.isChild("/allowed", "/allowed/link/c.cfg"), "a link to a sibling");
        check(!ids.isChild("/", "/../files2/d.cfg"), "outside the top");
        check(!ids.isChild("/../files2", "/../files2/d.cfg"), "a parent outside the top");

        check(ids.file("/x/..").equals(ids.top), "the top by another id");
        check(ids.id(ids.file("/allowed/sub/a.cfg")).equals("/allowed/sub/a.cfg"), "id and back");
        check(ids.id(ids.top).equals("/"), "the top's id");
        try {
            ids.file("/../files2/d.cfg");
            check(false, "a file outside the top was opened");
        } catch (FileNotFoundException expected) {
        }
        System.out.println("FolderIds: ok");
    }

    private static void check(boolean ok, String what) {
        if (!ok) throw new AssertionError(what);
    }
}
