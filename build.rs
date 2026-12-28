//! The icon, the version and the manifest of rippledock.exe.

fn main() {
    for f in ["app.rc", "app.manifest", "ripple.ico"] {
        println!("cargo:rerun-if-changed=res/{f}");
    }
    let v: Vec<String> = ["MAJOR", "MINOR", "PATCH"].iter().map(|p| std::env::var(format!("CARGO_PKG_VERSION_{p}")).unwrap()).collect();
    let defines = [format!("VERSION_NUMBERS={},0", v.join(",")), format!("VERSION_TEXT=\"{}\"", v.join("."))];
    embed_resource::compile("res/app.rc", &defines).manifest_required().expect("the resources of rippledock.exe");
}
