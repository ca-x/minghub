fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios")
        && std::env::var_os("CARGO_FEATURE_GUI").is_some()
    {
        println!("cargo:rerun-if-changed=../../ios/Host.m");
        cc::Build::new()
            .file("../../ios/Host.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("ming_host");
        println!("cargo:rustc-link-lib=framework=NetworkExtension");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
