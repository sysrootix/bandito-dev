fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/biometrics.m");
        cc::Build::new()
            .file("src/biometrics.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("biometrics");
        println!("cargo:rustc-link-lib=framework=LocalAuthentication");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
    tauri_build::build()
}
