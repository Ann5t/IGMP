fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("ohos") {
        return;
    }
    println!("cargo:rerun-if-changed=bridge");
    println!("cargo:rerun-if-env-changed=IGMP_OHOS_KEY");
    cc::Build::new()
        .files(["bridge/audio.c", "bridge/host.c", "bridge/surface.c"])
        .std("c11")
        .warnings(true)
        .warnings_into_errors(true)
        .flag("-fvisibility=hidden")
        .define("__OHOS_API__", "20")
        .compile("igmp_bridge");
    for lib in [
        "ohaudio",
        "ace_napi.z",
        "rawfile.z",
        "native_window",
        "native_buffer",
        "hilog_ndk.z",
    ] {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }
    println!("cargo:rustc-link-arg=-Wl,--no-undefined");
    println!("cargo:rustc-link-arg=-Wl,-soname,libigmp_harmony.so");
}
