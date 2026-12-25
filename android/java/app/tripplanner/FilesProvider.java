package app.tripplanner;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.util.Locale;

/**
 * Lets another app read one attachment or calendar file that was opened with
 * it. Not exported: only an address handed out by the app itself works.
 */
public class FilesProvider extends ContentProvider {
    static Uri uri(File file) {
        return new Uri.Builder().scheme("content").authority("app.tripplanner.files")
                .appendPath(file.getParentFile().getName()).appendPath(file.getName()).build();
    }

    static String type(String name) {
        String kind = name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT);
        if (kind.equals("ics")) {
            return "text/calendar";
        }
        String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(kind);
        return type == null ? "application/octet-stream" : type;
    }

    private File file(Uri uri) throws FileNotFoundException {
        File root = getContext().getFilesDir();
        File file = new File(root, uri.getPath());
        try {
            String path = file.getCanonicalPath();
            String base = root.getCanonicalPath();
            if (!path.startsWith(base + "/attachments/") && !path.startsWith(base + "/shared/")) {
                throw new FileNotFoundException();
            }
        } catch (IOException e) {
            throw new FileNotFoundException();
        }
        return file;
    }

    /** The stored name without what makes it unique. */
    private static String title(File file) {
        return file.getName().substring(file.getName().indexOf('~') + 1);
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public String getType(Uri uri) {
        return type(uri.getLastPathSegment());
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] args, String order) {
        try {
            File file = file(uri);
            String[] columns = projection != null ? projection
                    : new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
            MatrixCursor cursor = new MatrixCursor(columns);
            Object[] row = new Object[columns.length];
            for (int i = 0; i < columns.length; i++) {
                if (columns[i].equals(OpenableColumns.DISPLAY_NAME)) {
                    row[i] = title(file);
                } else if (columns[i].equals(OpenableColumns.SIZE)) {
                    row[i] = file.length();
                }
            }
            cursor.addRow(row);
            return cursor;
        } catch (FileNotFoundException e) {
            return null;
        }
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        return null;
    }

    @Override
    public int delete(Uri uri, String selection, String[] args) {
        return 0;
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] args) {
        return 0;
    }
}
