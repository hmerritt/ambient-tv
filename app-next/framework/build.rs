use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=ANDROID_NDK_HOME");
    if env::var_os("CARGO_FEATURE_VULKAN").is_none()
        || env::var("CARGO_CFG_TARGET_OS").unwrap() != "android"
    {
        return;
    }
    let host = match env::consts::OS {
        "windows" => "windows-x86_64",
        "macos" => "darwin-x86_64",
        _ => "linux-x86_64",
    };
    let compiler =
        PathBuf::from(env::var_os("ANDROID_NDK_HOME").expect("Set ANDROID_NDK_HOME for glslc"))
            .join("shader-tools")
            .join(host)
            .join(format!("glslc{}", env::consts::EXE_SUFFIX));
    for stage in ["quad.vert", "quad.frag"] {
        let src = format!("src/render/vk/{stage}");
        println!("cargo:rerun-if-changed={src}");
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("{stage}.spv"));
        let status = Command::new(&compiler)
            .args(["-O", "--target-env=vulkan1.1", &src, "-o"])
            .arg(out)
            .status()
            .expect("NDK glslc");
        assert!(status.success(), "shader failed: {src}");
    }
}
