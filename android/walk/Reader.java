import android.accessibilityservice.AccessibilityServiceInfo;
import android.app.UiAutomation;
import android.graphics.Rect;
import android.view.accessibility.AccessibilityNodeInfo;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.util.concurrent.TimeoutException;

/**
 * Reads the screen for the walk, on the phone: for every line it hears, it answers with what is on
 * the screen as XML.
 *
 * <p>It joins Android's accessibility once and stays, as a screen reader does. `uiautomator dump`
 * joins and leaves for each reading, and a web view builds its part of the screen only while
 * somebody is there: it often gave half a page. phone.py builds this and runs it from the shell.
 */
public final class Reader {
    private static int w, h;

    public static void main(String[] args) throws Exception {
        w = Integer.parseInt(args[0]);
        h = Integer.parseInt(args[1]);
        // The shell's own way in, which `uiautomator` takes too. It is not part of the SDK.
        Class<?> wrapper = Class.forName("com.android.uiautomator.core.UiAutomationShellWrapper");
        Object way = wrapper.getConstructor().newInstance();
        wrapper.getMethod("connect").invoke(way);
        UiAutomation phone = (UiAutomation) wrapper.getMethod("getUiAutomation").invoke(way);
        join(phone);
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in));
        PrintStream out = new PrintStream(System.out, false, "UTF-8");
        while (in.readLine() != null) {
            try {
                phone.waitForIdle(300, 4000);
            } catch (TimeoutException e) {
                // Something on the screen keeps moving.
            }
            StringBuilder said = new StringBuilder("<screen>");
            try {
                forget(phone);
                AccessibilityNodeInfo top = phone.getRootInActiveWindow();
                if (top != null) add(said, top, false);
            } catch (RuntimeException e) {
                // The window went away meanwhile: the walk asks again.
                said.setLength("<screen>".length());
            }
            out.println(said.append("</screen>"));
            out.flush();
        }
        System.exit(0);
    }

    private static void join(UiAutomation phone) {
        AccessibilityServiceInfo how = phone.getServiceInfo();
        how.flags |= AccessibilityServiceInfo.FLAG_INCLUDE_NOT_IMPORTANT_VIEWS | AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS;
        phone.setServiceInfo(how);
    }

    /** Every reading is a new one: nothing is kept of what was read before. */
    private static void forget(UiAutomation phone) {
        try {
            UiAutomation.class.getMethod("clearCache").invoke(phone);
        } catch (ReflectiveOperationException e) {
            // Before Android 14 only joining again does it. A web view then starts its part over.
            join(phone);
        }
    }

    private static void add(StringBuilder to, AccessibilityNodeInfo node, boolean web) {
        web = web || "android.webkit.WebView".contentEquals(String.valueOf(node.getClassName()));
        Rect box = new Rect();
        node.getBoundsInScreen(box);
        if (!box.intersect(0, 0, w, h)) box.setEmpty();
        to.append("<node resource-id=\"").append(safe(node.getViewIdResourceName()))
            .append("\" text=\"").append(safe(node.getText()))
            .append("\" content-desc=\"").append(safe(node.getContentDescription()))
            .append("\" checked=\"").append(node.isChecked())
            .append("\" selected=\"").append(node.isSelected())
            .append("\" enabled=\"").append(node.isEnabled())
            .append("\" bounds=\"").append(box.left + "," + box.top + "," + box.right + "," + box.bottom).append("\">");
        for (int i = 0; i < node.getChildCount(); i++) {
            AccessibilityNodeInfo child = node.getChild(i);
            if (child == null && web) to.append("<node text=\"NULL CHILD\" bounds=\"1,1,2,2\"/>");
            if (child != null && web && !child.isVisibleToUser()) to.append("<node text=\"NOT SEEN\" bounds=\"1,1,2,2\"/>");
            if (child != null && (web || child.isVisibleToUser())) add(to, child, web);
        }
        to.append("</node>");
    }

    /** One line of XML. */
    private static String safe(CharSequence words) {
        if (words == null) return "";
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < words.length(); i++) {
            char c = words.charAt(i);
            if (c == '&') out.append("&amp;");
            else if (c == '<') out.append("&lt;");
            else if (c == '>') out.append("&gt;");
            else if (c == '"') out.append("&quot;");
            else if (c == '\n') out.append("&#10;");
            else if (c >= ' ' && c < 0xFFFE) out.append(c);
        }
        return out.toString();
    }
}
