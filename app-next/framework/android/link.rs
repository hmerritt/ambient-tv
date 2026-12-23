// Shared by final cdylibs. Also align the 32-bit ABIs on NDK versions that
// only default to flexible page sizes for 64-bit libraries.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rustc-link-arg-cdylib=-Wl,-z,max-page-size=16384");
    }
    println!("cargo:rerun-if-changed={}", file!());
}
