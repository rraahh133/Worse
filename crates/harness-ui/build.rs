fn main() {
    let automation = std::env::var_os("CARGO_FEATURE_AUTOMATION").is_some();
    // `live-preview` feature: the generated code loads ui/app.slint at run time and reloads it on save.
    if std::env::var_os("CARGO_FEATURE_LIVE_PREVIEW").is_some() {
        std::env::set_var("SLINT_LIVE_PREVIEW", "1");
    }
    println!("cargo:rerun-if-changed=lang");
    println!("cargo:rerun-if-changed=ui");
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("lang")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        .with_debug_info(automation);
    if let Err(error) = slint_build::compile_with_config("ui/app.slint", config) {
        println!("cargo:warning=slint compile failed: {error}");
        std::process::exit(1);
    }
}
