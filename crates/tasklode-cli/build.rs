fn main() {
    println!(
        "cargo:rustc-env=TASKLODE_TARGET={}",
        std::env::var("TARGET").unwrap()
    );
    println!("cargo:rerun-if-changed=build.rs");
}
