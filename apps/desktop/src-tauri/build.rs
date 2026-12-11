fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/biometrics.m");
        println!("cargo:rerun-if-changed=src/speech.m");
        cc::Build::new()
            .file("src/biometrics.m")
            .file("src/speech.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("bandito_native");
        println!("cargo:rustc-link-lib=framework=LocalAuthentication");
        println!("cargo:rustc-link-lib=framework=Foundation");
        // Speech recognition is optional on macOS releases older than 10.15.
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,Speech");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
    }
    tauri_build::build()
}
