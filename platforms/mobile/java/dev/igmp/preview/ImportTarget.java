package dev.igmp.preview;

import java.io.File;
import java.io.IOException;
import java.util.regex.Pattern;

final class ImportTarget {
    private static final Pattern PACK_PATH = Pattern.compile(
        "(lab/)?libraries/[0-9a-f]{64}/imports/[a-z0-9_-]{1,96}");

    static String save(File home, File pack) {
        return home.toPath().relativize(pack.toPath()).toString().replace(File.separatorChar, '/');
    }

    static File resolve(File home, String target) throws IOException {
        if (target == null || !PACK_PATH.matcher(target).matches()) {
            return null;
        }
        File root = new File(home.getCanonicalFile(), target);
        return root.isDirectory() && root.equals(root.getCanonicalFile()) ? root : null;
    }
}
