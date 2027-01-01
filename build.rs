fn main() {
    let cfg = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app.slint", cfg).unwrap();
    println!("cargo:rerun-if-changed=ui");
    // Windows'ta dosya simgesi ve sürüm bilgisi (kaynak: ui/lodos.rc)
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bins={dir}/ui/lodos.res");
    }
}
