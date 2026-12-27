use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=../interface/dist");

    if !Path::new("../interface/dist/index.html").exists() {
        panic!("a interface ainda não foi montada: rode `npm ci` e `npm run build` na pasta interface");
    }

    let mut recursos = winresource::WindowsResource::new();
    recursos.set("ProductName", "Sondar");
    recursos.set("FileDescription", "Sondar");
    recursos.set("OriginalFilename", "meu-crm.exe");
    recursos.set_icon("assets/icone.ico");
    recursos.set_manifest_file("assets/app.manifest");
    recursos.compile().expect("ícone e manifesto do executável");
}
