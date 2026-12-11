fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/biometrics.m");
        println!("cargo:rerun-if-changed=src/speech.m");
        println!("cargo:rerun-if-changed=src/calendar_ek.m");
        cc::Build::new()
            .file("src/biometrics.m")
            .file("src/speech.m")
            .file("src/calendar_ek.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("bandito_native");
        println!("cargo:rustc-link-lib=framework=LocalAuthentication");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=EventKit");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        // Speech recognition is optional on macOS releases older than 10.15.
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,Speech");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
    }
    tauri_build::build()
}
