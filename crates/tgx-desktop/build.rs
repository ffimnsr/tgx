use std::process::Command;

fn run_pkg_config(flag: &str, packages: &[&str]) -> String {
    let output = Command::new("pkg-config")
        .arg(flag)
        .args(packages)
        .output()
        .unwrap_or_else(|error| panic!("failed to run pkg-config: {error}"));
    assert!(
        output.status.success(),
        "pkg-config {flag} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn build_webrtc_shim() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "linux" {
        return;
    }
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("missing manifest dir");
    let out_dir = std::env::var("OUT_DIR").expect("missing OUT_DIR");
    let source = format!("{manifest_dir}/native/webrtc_shim.c");
    println!("cargo:rerun-if-changed={source}");
    let packages = [
        "gstreamer-webrtc-1.0",
        "gstreamer-sdp-1.0",
        "gstreamer-1.0",
        "gobject-2.0",
        "glib-2.0",
    ];
    let cflags = run_pkg_config("--cflags", &packages);
    let libs = run_pkg_config("--libs", &packages);

    let object = format!("{out_dir}/webrtc_shim.o");
    let archive = format!("{out_dir}/libtgx_webrtc_shim.a");
    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let mut compile = Command::new(compiler);
    compile
        .args(["-fPIC", "-O2", "-std=c11", "-c"])
        .arg(&source)
        .arg("-o")
        .arg(&object);
    for flag in cflags.split_whitespace() {
        compile.arg(flag);
    }
    let status = compile.status().expect("failed to launch C compiler");
    assert!(status.success(), "failed to compile webrtc_shim.c");

    let status = Command::new("ar")
        .arg("crs")
        .arg(&archive)
        .arg(&object)
        .status()
        .expect("failed to launch ar");
    assert!(status.success(), "failed to archive webrtc_shim");

    println!("cargo:rustc-link-search=native={out_dir}");
    println!("cargo:rustc-link-lib=static=tgx_webrtc_shim");
    for token in libs.split_whitespace() {
        if let Some(path) = token.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={path}");
        } else if let Some(lib) = token.strip_prefix("-l") {
            println!("cargo:rustc-link-lib=dylib={lib}");
        }
    }
}

fn main() {
    build_webrtc_shim();
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    let commit = Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .current_dir(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into()))
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|commit| !commit.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=TGX_BUILD_COMMIT={commit}");
}
