fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rustc-link-lib=dylib=pcap");
        println!("cargo:rustc-link-lib=dylib=proc");
    }
}
