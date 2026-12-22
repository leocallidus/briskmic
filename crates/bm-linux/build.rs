fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    let pw = pkg_config::Config::new()
        .atleast_version("1.0")
        .probe("libpipewire-0.3")
        .expect("Install PipeWire development headers");
    cc::Build::new()
        .file("src/pipewire.c")
        .includes(pw.include_paths)
        .flag("-std=gnu11")
        .compile("bm_pipewire");
    println!("cargo:rerun-if-changed=src/pipewire.c");
}
