package dev.igmp.preview;

import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;

/** Run with java -ea after compiling this file and ImportTarget.java together. */
public final class ImportTargetTest {
    public static void main(String[] args) throws Exception {
        Path home = Files.createTempDirectory("igmp-import");
        String library = "libraries/" + "a".repeat(64) + "/imports/";
        for (String prefix : new String[]{"", "lab/"}) {
            String relative = prefix + library + "game-1";
            File pack = Files.createDirectories(home.resolve(relative)).toFile();
            String saved = ImportTarget.save(home.toFile(), pack);
            assert saved.equals(relative);
            assert pack.getCanonicalFile().equals(ImportTarget.resolve(home.toFile(), saved));
            Files.delete(pack.toPath());
            assert ImportTarget.resolve(home.toFile(), saved) == null;
        }
        Files.createDirectories(home.resolve("diagnostics"));
        assert ImportTarget.resolve(home.toFile(), "diagnostics") == null;
        assert ImportTarget.resolve(home.toFile(), library + "../../..") == null;
        assert ImportTarget.resolve(home.toFile(), library + ".") == null;
        try (var tree = Files.walk(home)) {
            for (Path path : tree.sorted(java.util.Comparator.reverseOrder()).toList()) {
                Files.delete(path);
            }
        }
    }
}
