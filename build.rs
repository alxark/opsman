fn main() {
    println!("cargo::rerun-if-changed=Info.plist");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // AppKit reads the app menu name from the binary when launched without an .app bundle.
        let plist = concat!(env!("CARGO_MANIFEST_DIR"), "/Info.plist");
        println!("cargo::rustc-link-arg-bin=opsman=-Wl,-sectcreate,__TEXT,__info_plist,{plist}");
    }
}
