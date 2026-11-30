fn main() {
    // The icon is embedded as a resource; without this a changed icon is not picked up.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    tauri_build::build()
}
