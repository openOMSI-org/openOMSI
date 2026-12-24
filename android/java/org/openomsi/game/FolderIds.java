package org.openomsi.game;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;

/** The files behind {@link FilesProvider}'s document ids: paths below one folder, "/" for the folder itself. */
final class FolderIds {
    static final String TOP = "/";
    final File top;

    FolderIds(File folder) throws FileNotFoundException {
        top = canonical(folder);
    }

    File file(String id) throws FileNotFoundException {
        File f = canonical(new File(top, id));
        if (!within(top, f)) throw new FileNotFoundException(id);
        return f;
    }

    String id(File f) {
        String rest = f.getPath().substring(top.getPath().length());
        return rest.isEmpty() ? TOP : rest;
    }

    /** Android asks this to keep an app that was given one folder inside it: compared as resolved files, never as ids. */
    boolean isChild(String parent, String id) {
        try {
            return within(file(parent), file(id));
        } catch (FileNotFoundException e) {
            return false;
        }
    }

    private static boolean within(File dir, File f) {
        return f.equals(dir) || f.getPath().startsWith(dir.getPath() + "/");
    }

    private static File canonical(File f) throws FileNotFoundException {
        try {
            return f.getCanonicalFile();
        } catch (IOException e) {
            throw new FileNotFoundException(e.toString());
        }
    }
}
