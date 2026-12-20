package dev.igmp.preview;

import java.io.File;
import java.io.IOException;

/** Keep the selected library and pack across recreation, relative to this app's private root. */
final class ImportTarget {
    static String save(File home, File pack) {
        return home.toPath().relativize(pack.toPath()).toString().replace(File.separatorChar, '/');
    }

    static File resolve(File home, String target) throws IOException {
        if (target == null || !target.matches("(lab/)?libraries/[0-9a-f]{64}/imports/[a-z0-9_-]{1,96}")) {
            return null;
        }
        File root = new File(home.getCanonicalFile(), target);
        return root.isDirectory() && root.equals(root.getCanonicalFile()) ? root : null;
    }
}
