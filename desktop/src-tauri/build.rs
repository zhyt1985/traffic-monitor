fn main() {
    #[cfg(target_os = "macos")]
    {
        use std::env;
        use std::path::PathBuf;
        use std::process::Command;

        println!("cargo:rerun-if-changed=src/touchid_macos.m");
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
        let obj_path = out_dir.join("touchid_macos.o");
        let lib_path = out_dir.join("libtouchid_macos.a");

        let status = Command::new("clang")
            .args([
                "-fobjc-arc",
                "-O2",
                "-c",
                "src/touchid_macos.m",
                "-o",
                obj_path.to_str().unwrap(),
            ])
            .status()
            .expect("failed to invoke clang for touchid_macos.m");
        assert!(status.success(), "clang failed to compile touchid_macos.m");

        let ar_status = Command::new("ar")
            .args([
                "rcs",
                lib_path.to_str().unwrap(),
                obj_path.to_str().unwrap(),
            ])
            .status()
            .expect("failed to invoke ar for libtouchid_macos.a");
        assert!(ar_status.success(), "ar failed to archive libtouchid_macos.a");

        println!("cargo:rustc-link-search=native={}", out_dir.display());
        println!("cargo:rustc-link-lib=static=touchid_macos");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=LocalAuthentication");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }

    tauri_build::build()
}
