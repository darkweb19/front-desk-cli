fn main() {
    println!("cargo:rerun-if-env-changed=FRONTDESK_BUILD_REVISION");
    tauri_build::build()
}
