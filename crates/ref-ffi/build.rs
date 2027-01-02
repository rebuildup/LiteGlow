// ref-ffi build script: compile the verbatim legacy kernel (ref/) with the
// cc crate at -O2 so benches measure the old implementation compiled the
// same way `make -C ref` builds the golden harness.

fn main() {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../");
    let ref_dir = repo_root.join("ref");

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .flag("-ffp-contract=off")
        .opt_level(2)
        .debug(false)
        .warnings(false)
        .include(&ref_dir)
        .include(&repo_root)
        .file(ref_dir.join("legacy_entry.cpp"))
        .compile("refkernel");

    println!(
        "cargo:rerun-if-changed={}",
        ref_dir.join("legacy_entry.cpp").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        ref_dir.join("liteglow_kernel_extracted.inc").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        ref_dir.join("sdk_types.h").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        repo_root.join("LiteGlowRenderFFI.h").display()
    );
}
