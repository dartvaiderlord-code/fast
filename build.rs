fn main() {
    println!("cargo:rerun-if-changed=assets/rusty.rc");
    println!("cargo:rerun-if-changed=assets/rusty.ico");
    println!("cargo:rerun-if-changed=assets/rusty.manifest");
    if cfg!(windows) {
        embed_resource::compile_for("assets/rusty.rc", ["Rusty"], embed_resource::NONE)
            .manifest_required()
            .expect("compile Rusty Windows resources");
    }
}
