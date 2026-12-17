fn main() {
    println!("cargo:rerun-if-changed=stash.rc");
    println!("cargo:rerun-if-changed=stash.manifest");
    embed_resource::compile("stash.rc", embed_resource::NONE)
        .manifest_required()
        .expect("embedding stash.manifest");
}
