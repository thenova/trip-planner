package app.tripplanner;

import android.app.Dialog;
import android.content.ActivityNotFoundException;
import android.app.NativeActivity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.ImageDecoder;
import android.graphics.Insets;
import android.graphics.drawable.ColorDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.text.Editable;
import android.text.Html;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.webkit.WebView;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;

/** What the Rust app cannot do itself: keyboard, pickers, clipboard, web view. */
public class MainActivity extends NativeActivity {
    static {
        System.loadLibrary("trip_planner");
    }

    // Kinds of message for send(); keep in step with src/android.rs.
    private static final int TYPED = 1, ENTER = 2, INSETS = 3, KEYBOARD_CLOSED = 4,
            PICTURE = 5, SAVE_FILE = 6, MESSAGE = 7, PAUSED = 8, PASTE = 9, ATTACHMENT = 10,
            SYNC_PICKED = 11, SYNC_READ = 12, SYNC_WRITTEN = 13, RESUMED = 14;
    private static final int PICK_PICTURE = 1, SAVE_AS = 2, OPEN_SAVE = 3, PICK_FILE = 4, PICK_SYNC = 5;
    /** Spaces kept in the hidden field so that there is always something to delete. */
    private static final String PADDING = "                                                                ";

    private native void setUp(Context context);

    private native void send(int kind, String value);

    private Dialog keyboard;
    private File fileToSave;

    @Override
    protected void onCreate(Bundle state) {
        setUp(getApplicationContext());
        super.onCreate(state);
        getWindow().getDecorView().setOnApplyWindowInsetsListener((view, insets) -> {
            if (keyboard == null) {
                Insets bars = insets.getInsets(WindowInsets.Type.systemBars());
                send(INSETS, bars.top + "," + bars.bottom);
            }
            return view.onApplyWindowInsets(insets);
        });
    }

    @Override
    protected void onPause() {
        send(PAUSED, "");
        super.onPause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        send(RESUMED, "");
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        // The native side cannot start twice in one process.
        if (isFinishing()) {
            android.os.Process.killProcess(android.os.Process.myPid());
        }
    }

    /** Called from Rust, on its own thread. */
    public void command(String name, String argument) {
        runOnUiThread(() -> {
            try {
                run(name, argument);
            } catch (Exception e) {
                send(MESSAGE, "That did not work: " + e.getMessage());
            }
        });
    }

    private void run(String name, String argument) throws Exception {
        switch (name) {
            case "keyboard":
                if (argument.equals("show")) {
                    showKeyboard();
                } else {
                    hideKeyboard();
                }
                break;
            case "pickPicture":
                startActivityForResult(open("image/*"), PICK_PICTURE);
                break;
            case "pastePicture":
                pastePicture();
                break;
            case "pasteText":
                pasteText();
                break;
            case "saveAs":
                saveAs(new File(argument));
                break;
            case "openSaveFile":
                startActivityForResult(open("*/*"), OPEN_SAVE);
                break;
            case "pickFile":
                startActivityForResult(open("*/*"), PICK_FILE);
                break;
            case "openFile":
                openFile(new File(argument));
                break;
            case "openUrl":
                openUrl(argument);
                break;
            case "syncPick":
                Intent pick = argument.equals("create")
                        ? new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                                .setType("application/octet-stream")
                                .putExtra(Intent.EXTRA_TITLE, "japan-trip-shared.jplan")
                        : open("*/*");
                startActivityForResult(pick, PICK_SYNC);
                break;
            case "syncRead":
                syncRead(Uri.parse(argument));
                break;
            case "syncWrite":
                String[] parts = argument.split("\n", 2);
                syncWrite(Uri.parse(parts[0]), new File(parts[1]));
                break;
            case "viewHtml":
                viewHtml(new File(argument));
                break;
            case "copyHtml":
                copyHtml(new File(argument));
                break;
            case "background":
                moveTaskToBack(true);
                break;
            default:
                break;
        }
    }

    // ------------------------------------------------------------- keyboard

    /**
     * A see-through window holding a hidden text field. The keyboard types into
     * the field; what changes there is passed on to the app. Touches go through
     * to the app underneath.
     */
    private void showKeyboard() {
        if (keyboard != null) {
            return;
        }
        Dialog dialog = new Dialog(this, android.R.style.Theme_Translucent_NoTitleBar);
        EditText field = new EditText(this);
        field.setAlpha(0f);
        field.setCursorVisible(false);
        field.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        field.setImeOptions(EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN);
        field.setText(PADDING);
        field.setSelection(PADDING.length());
        field.addTextChangedListener(new TextWatcher() {
            private String last = PADDING;

            @Override
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {
            }

            @Override
            public void onTextChanged(CharSequence s, int start, int before, int count) {
            }

            @Override
            public void afterTextChanged(Editable s) {
                String now = s.toString();
                int same = 0;
                while (same < now.length() && same < last.length() && now.charAt(same) == last.charAt(same)) {
                    same++;
                }
                if (same > 0 && Character.isHighSurrogate(last.charAt(same - 1))) {
                    same--;
                }
                int deleted = last.codePointCount(same, last.length());
                String added = now.substring(same);
                last = now;
                if (deleted > 0 || !added.isEmpty()) {
                    send(TYPED, deleted + "\n" + added);
                }
                if (now.length() < 8) {
                    last = PADDING;
                    field.setText(PADDING);
                    field.setSelection(PADDING.length());
                }
            }
        });
        dialog.setContentView(field);
        dialog.setOnCancelListener(d -> closedByUser());

        Window window = dialog.getWindow();
        window.addFlags(WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE);
        window.clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
        window.setBackgroundDrawable(new ColorDrawable(0));
        window.setLayout(WindowManager.LayoutParams.MATCH_PARENT, WindowManager.LayoutParams.MATCH_PARENT);
        window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        window.setDecorFitsSystemWindows(false);

        boolean[] wasUp = {false};
        window.getDecorView().setOnApplyWindowInsetsListener((view, insets) -> {
            Insets bars = insets.getInsets(WindowInsets.Type.systemBars());
            int ime = insets.getInsets(WindowInsets.Type.ime()).bottom;
            send(INSETS, bars.top + "," + Math.max(ime, bars.bottom));
            if (ime > 0) {
                wasUp[0] = true;
            } else if (wasUp[0]) {
                // Put away with the back button or gesture.
                view.post(this::closedByUser);
            }
            return view.onApplyWindowInsets(insets);
        });

        keyboard = dialog;
        dialog.show();
        field.requestFocus();
        field.postDelayed(() -> field.getWindowInsetsController().show(WindowInsets.Type.ime()), 100);
    }

    private void closedByUser() {
        if (keyboard != null) {
            hideKeyboard();
            send(KEYBOARD_CLOSED, "");
        }
    }

    private void hideKeyboard() {
        if (keyboard == null) {
            return;
        }
        Dialog dialog = keyboard;
        keyboard = null;
        dialog.dismiss();
        getWindow().getDecorView().requestApplyInsets();
        WindowInsets insets = getWindow().getDecorView().getRootWindowInsets();
        if (insets != null) {
            Insets bars = insets.getInsets(WindowInsets.Type.systemBars());
            send(INSETS, bars.top + "," + bars.bottom);
        }
    }

    // ------------------------------------------------------------- files

    private static Intent open(String type) {
        return new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(type);
    }

    private void saveAs(File file) {
        fileToSave = file;
        String type = file.getName().endsWith(".html") ? "text/html"
                : file.getName().endsWith(".ics") ? "text/calendar" : "application/octet-stream";
        startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType(type)
                .putExtra(Intent.EXTRA_TITLE, file.getName()), SAVE_AS);
    }

    private File shared(String name) {
        File dir = new File(getFilesDir(), "shared");
        dir.mkdirs();
        return new File(dir, name);
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (result != RESULT_OK || data == null || data.getData() == null) {
            return;
        }
        Uri uri = data.getData();
        try {
            if (request == PICK_PICTURE) {
                picture(uri);
            } else if (request == SAVE_AS && fileToSave != null) {
                try (OutputStream out = getContentResolver().openOutputStream(uri, "wt")) {
                    Files.copy(fileToSave.toPath(), out);
                }
                send(MESSAGE, "Saved.");
            } else if (request == OPEN_SAVE) {
                File copy = shared("opened.jplan");
                try (InputStream in = getContentResolver().openInputStream(uri);
                        OutputStream out = new FileOutputStream(copy)) {
                    in.transferTo(out);
                }
                send(SAVE_FILE, copy.getPath());
            } else if (request == PICK_FILE) {
                attach(uri);
            } else if (request == PICK_SYNC) {
                // Keep access after the app is closed.
                getContentResolver().takePersistableUriPermission(uri,
                        Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
                send(SYNC_PICKED, uri.toString());
            }
        } catch (Exception e) {
            send(MESSAGE, "That did not work: " + e.getMessage());
        }
    }

    /** Copies a picked document where the app can take it from, under its own name. */
    private void attach(Uri uri) throws IOException {
        String name = "attachment";
        try (Cursor cursor = getContentResolver().query(uri,
                new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && cursor.getString(0) != null) {
                name = cursor.getString(0).replace('/', '_');
            }
        }
        File dir = shared("picked");
        dir.mkdirs();
        File copy = new File(dir, name);
        try (InputStream in = getContentResolver().openInputStream(uri);
                OutputStream out = new FileOutputStream(copy)) {
            in.transferTo(out);
        }
        send(ATTACHMENT, copy.getPath());
    }

    private void openFile(File file) {
        Intent view = new Intent(Intent.ACTION_VIEW)
                .setDataAndType(FilesProvider.uri(file), FilesProvider.type(file.getName()))
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        try {
            startActivity(view);
        } catch (ActivityNotFoundException e) {
            send(MESSAGE, "No app on this phone opens this kind of file.");
        }
    }

    private void openUrl(String url) {
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
        } catch (ActivityNotFoundException e) {
            send(MESSAGE, "No app on this phone opens links.");
        }
    }

    // ------------------------------------------------------------- shared file
    // In the background: a cloud drive may take a while.

    private void syncRead(Uri uri) {
        File copy = shared("sync-in.jplan");
        new Thread(() -> {
            try (InputStream in = getContentResolver().openInputStream(uri);
                    OutputStream out = new FileOutputStream(copy)) {
                long size = in.transferTo(out);
                send(SYNC_READ, size == 0 ? "" : copy.getPath());
            } catch (Exception e) {
                send(SYNC_READ, "!" + e.getMessage());
            }
        }).start();
    }

    private void syncWrite(Uri uri, File file) {
        new Thread(() -> {
            try (OutputStream out = getContentResolver().openOutputStream(uri, "wt")) {
                Files.copy(file.toPath(), out);
            } catch (Exception e) {
                send(SYNC_WRITTEN, String.valueOf(e.getMessage()));
                return;
            }
            send(SYNC_WRITTEN, "");
        }).start();
    }

    // ------------------------------------------------------------- pictures and clipboard

    /** Turns any picture into an upright PNG of reasonable size for the app. */
    private void picture(Uri uri) throws IOException {
        Bitmap bitmap = ImageDecoder.decodeBitmap(
                ImageDecoder.createSource(getContentResolver(), uri), (decoder, info, source) -> {
                    decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                    int longest = Math.max(info.getSize().getWidth(), info.getSize().getHeight());
                    if (longest > 2048) {
                        decoder.setTargetSize(info.getSize().getWidth() * 2048 / longest,
                                info.getSize().getHeight() * 2048 / longest);
                    }
                });
        File file = shared("picture.png");
        try (OutputStream out = new FileOutputStream(file)) {
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out);
        }
        send(PICTURE, file.getPath());
    }

    private ClipData.Item clipboard() {
        ClipData clip = ((ClipboardManager) getSystemService(CLIPBOARD_SERVICE)).getPrimaryClip();
        return clip == null || clip.getItemCount() == 0 ? null : clip.getItemAt(0);
    }

    private void pastePicture() {
        ClipData.Item item = clipboard();
        try {
            if (item != null && item.getUri() != null) {
                picture(item.getUri());
                return;
            }
        } catch (IOException | SecurityException e) {
            // Not a picture we may read; say so below.
        }
        send(MESSAGE, "There is no picture on the clipboard. Use \"Add picture\" for a screenshot.");
    }

    private void pasteText() {
        ClipData.Item item = clipboard();
        CharSequence text = item == null ? null : item.coerceToText(this);
        if (text == null || text.length() == 0) {
            send(MESSAGE, "There is no text on the clipboard.");
        } else {
            send(PASTE, text.toString());
        }
    }

    private void copyHtml(File file) throws IOException {
        String html = new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
        String plain = Html.fromHtml(html, Html.FROM_HTML_MODE_COMPACT).toString();
        try {
            ((ClipboardManager) getSystemService(CLIPBOARD_SERVICE))
                    .setPrimaryClip(ClipData.newHtmlText("Trip plan", plain, html));
        } catch (RuntimeException e) {
            send(MESSAGE, "The plan is too large for the clipboard; use the web page instead.");
        }
    }

    // ------------------------------------------------------------- web page

    private void viewHtml(File file) throws IOException {
        String html = new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
        Dialog dialog = new Dialog(this, android.R.style.Theme_DeviceDefault_NoActionBar);
        LinearLayout column = new LinearLayout(this);
        column.setOrientation(LinearLayout.VERTICAL);
        LinearLayout bar = new LinearLayout(this);
        Button close = new Button(this);
        close.setText("Close");
        close.setOnClickListener(v -> dialog.dismiss());
        Button save = new Button(this);
        save.setText("Save…");
        save.setOnClickListener(v -> saveAs(file));
        bar.addView(close);
        bar.addView(save);
        WebView page = new WebView(this);
        page.getSettings().setBuiltInZoomControls(true);
        page.getSettings().setDisplayZoomControls(false);
        // A page with a password unlocks itself with a script, and the browser only
        // offers its encryption to pages with a secure address. Other pages get neither.
        boolean locked = html.contains("<form id=\"lock\">");
        page.getSettings().setJavaScriptEnabled(locked);
        page.loadDataWithBaseURL(locked ? "https://localhost/" : "about:blank", html, "text/html", "UTF-8", null);
        column.addView(bar);
        column.addView(page, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        column.setFitsSystemWindows(true);
        dialog.setContentView(column);
        dialog.show();
    }
}
