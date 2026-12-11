fn main() {
    println!("cargo:rerun-if-changed=resources/windows/rmx4.rc");
    println!("cargo:rerun-if-changed=resources/windows/rmx4.manifest.xml");
    println!("cargo:rerun-if-changed=resources/windows/AppIcon.ico");

    #[cfg(target_os = "windows")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("resources/windows/rmx4.rc", embed_resource::NONE)
            .manifest_required()
            .expect("embed Windows icon and manifest resource");
    }
}
