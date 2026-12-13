/// Incorpora al ejecutable el icono, el manifiesto y los datos de producto de Windows.
fn main() {
    println!("cargo:rerun-if-changed=assets/luz-nocturna.rc");
    println!("cargo:rerun-if-changed=assets/luz-nocturna.ico");
    println!("cargo:rerun-if-changed=assets/luz-nocturna.manifest");
    embed_resource::compile("assets/luz-nocturna.rc", embed_resource::NONE)
        .manifest_required()
        .expect("No se pudieron compilar los recursos de Windows");
}
