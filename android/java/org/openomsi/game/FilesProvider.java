package org.openomsi.game;

import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.provider.DocumentsContract.Root;
import android.provider.DocumentsProvider;
import android.webkit.MimeTypeMap;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;

/**
 * The app's folder in Android/data, as a place in Android's Files app: no file manager may write
 * there by itself. In the Google Play build only (see scripts/build-android.sh).
 */
public final class FilesProvider extends DocumentsProvider {
    private static final String ROOT = "openOMSI";
    private static final String TOP = "/";
    private static final String[] ROOT_COLUMNS = {Root.COLUMN_ROOT_ID, Root.COLUMN_DOCUMENT_ID, Root.COLUMN_TITLE,
            Root.COLUMN_ICON, Root.COLUMN_FLAGS, Root.COLUMN_AVAILABLE_BYTES};
    private static final String[] DOCUMENT_COLUMNS = {Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME,
            Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS, Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED};

    private static String authority(Context c) {
        return c.getPackageName() + ".files";
    }

    /** Android's own Files app at this place; other apps answer the same request and may not show it. */
    static void open(Context c) {
        Intent i = new Intent(Intent.ACTION_VIEW);
        i.setDataAndType(DocumentsContract.buildRootUri(authority(c), ROOT), Root.MIME_TYPE_ITEM);
        i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
        for (String app : new String[] {"com.google.android.documentsui", "com.android.documentsui"}) {
            try {
                c.startActivity(i.setPackage(app));
                return;
            } catch (ActivityNotFoundException | SecurityException ignored) {
            }
        }
        c.startActivity(i.setPackage(null));
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    private File top() throws FileNotFoundException {
        File dir = getContext().getExternalFilesDir(null);
        if (dir == null) throw new FileNotFoundException("no storage");
        try {
            return dir.getCanonicalFile();
        } catch (IOException e) {
            throw new FileNotFoundException(e.toString());
        }
    }

    private File file(String id) throws FileNotFoundException {
        File top = top();
        try {
            File f = new File(top, id).getCanonicalFile();
            if (f.equals(top) || f.getPath().startsWith(top.getPath() + "/")) return f;
        } catch (IOException e) {
            throw new FileNotFoundException(e.toString());
        }
        throw new FileNotFoundException(id);
    }

    private String id(File f) throws FileNotFoundException {
        String rest = f.getPath().substring(top().getPath().length());
        return rest.isEmpty() ? TOP : rest;
    }

    private File named(File dir, String name) throws FileNotFoundException {
        if (name.isEmpty() || name.equals(".") || name.equals("..") || name.indexOf('/') >= 0) {
            throw new FileNotFoundException(name);
        }
        return new File(dir, name);
    }

    private void changed(File dir) throws FileNotFoundException {
        getContext().getContentResolver().notifyChange(children(id(dir)), null);
    }

    private Uri children(String id) {
        return DocumentsContract.buildChildDocumentsUri(authority(getContext()), id);
    }

    @Override
    public Cursor queryRoots(String[] projection) throws FileNotFoundException {
        MatrixCursor c = new MatrixCursor(projection != null ? projection : ROOT_COLUMNS);
        c.newRow()
                .add(Root.COLUMN_ROOT_ID, ROOT)
                .add(Root.COLUMN_DOCUMENT_ID, TOP)
                .add(Root.COLUMN_TITLE, getContext().getApplicationInfo().loadLabel(getContext().getPackageManager()))
                .add(Root.COLUMN_ICON, getContext().getApplicationInfo().icon)
                .add(Root.COLUMN_FLAGS, Root.FLAG_SUPPORTS_CREATE | Root.FLAG_SUPPORTS_IS_CHILD | Root.FLAG_LOCAL_ONLY)
                .add(Root.COLUMN_AVAILABLE_BYTES, top().getUsableSpace());
        return c;
    }

    @Override
    public Cursor queryDocument(String id, String[] projection) throws FileNotFoundException {
        MatrixCursor c = new MatrixCursor(projection != null ? projection : DOCUMENT_COLUMNS);
        row(c, file(id));
        return c;
    }

    @Override
    public Cursor queryChildDocuments(String id, String[] projection, String order) throws FileNotFoundException {
        MatrixCursor c = new MatrixCursor(projection != null ? projection : DOCUMENT_COLUMNS);
        File[] all = file(id).listFiles();
        if (all != null) {
            for (File f : all) row(c, f);
        }
        c.setNotificationUri(getContext().getContentResolver(), children(id));
        return c;
    }

    private void row(MatrixCursor c, File f) throws FileNotFoundException {
        if (!f.exists()) throw new FileNotFoundException(f.getName());
        String id = id(f);
        boolean dir = f.isDirectory();
        int flags = dir ? Document.FLAG_DIR_SUPPORTS_CREATE : Document.FLAG_SUPPORTS_WRITE;
        if (!id.equals(TOP)) flags |= Document.FLAG_SUPPORTS_DELETE | Document.FLAG_SUPPORTS_RENAME;
        c.newRow()
                .add(Document.COLUMN_DOCUMENT_ID, id)
                .add(Document.COLUMN_DISPLAY_NAME, id.equals(TOP) ? "openOMSI" : f.getName())
                .add(Document.COLUMN_MIME_TYPE, type(f, dir))
                .add(Document.COLUMN_FLAGS, flags)
                .add(Document.COLUMN_SIZE, dir ? null : f.length())
                .add(Document.COLUMN_LAST_MODIFIED, f.lastModified());
    }

    private static String type(File f, boolean dir) {
        if (dir) return Document.MIME_TYPE_DIR;
        String name = f.getName();
        String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substring(name.lastIndexOf('.') + 1).toLowerCase());
        return type == null ? "application/octet-stream" : type;
    }

    @Override
    public String getDocumentType(String id) throws FileNotFoundException {
        File f = file(id);
        return type(f, f.isDirectory());
    }

    @Override
    public boolean isChildDocument(String parent, String id) {
        return parent.equals(TOP) || id.startsWith(parent + "/");
    }

    @Override
    public ParcelFileDescriptor openDocument(String id, String mode, CancellationSignal signal) throws FileNotFoundException {
        return ParcelFileDescriptor.open(file(id), ParcelFileDescriptor.parseMode(mode));
    }

    /** What is there already is kept and written over, no "OMSI 2 (1)": a copy that was cut off goes on when it is started again. */
    @Override
    public String createDocument(String parent, String type, String name) throws FileNotFoundException {
        File dir = file(parent);
        File f = named(dir, name);
        boolean folder = Document.MIME_TYPE_DIR.equals(type);
        try {
            if (folder ? !f.isDirectory() && !f.mkdir() : !f.isFile() && !f.createNewFile()) {
                throw new FileNotFoundException(name);
            }
        } catch (IOException e) {
            throw new FileNotFoundException(e.toString());
        }
        changed(dir);
        return id(f);
    }

    @Override
    public String renameDocument(String id, String name) throws FileNotFoundException {
        File f = file(id);
        File to = named(f.getParentFile(), name);
        boolean sameFile = f.getName().equalsIgnoreCase(name);
        if (id.equals(TOP) || (to.exists() && !sameFile) || !f.renameTo(to)) throw new FileNotFoundException(name);
        changed(to.getParentFile());
        return id(to);
    }

    @Override
    public void deleteDocument(String id) throws FileNotFoundException {
        File f = file(id);
        if (f.equals(top()) || !delete(f)) throw new FileNotFoundException(id);
        revokeDocumentPermission(id);
        changed(f.getParentFile());
    }

    private static boolean delete(File f) {
        File[] all = f.listFiles();
        if (all != null) {
            for (File c : all) delete(c);
        }
        return f.delete();
    }
}
