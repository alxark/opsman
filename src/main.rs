mod config;
mod core;
mod i18n;
mod providers;
mod ui;

fn main() -> std::io::Result<()> {
    let config = config::Config::load().unwrap_or_else(|error| {
        let lang = i18n::Language::default();
        eprintln!(
            "~/.config/opsman/config.yaml: {} {}",
            lang.get(i18n::LOAD_SETTINGS),
            lang.get(config::error_message(&error))
        );
        config::Config::default()
    });
    let runtime = tokio::runtime::Runtime::new()?;
    let discovery = runtime.spawn_blocking(providers::discover);
    ui::run(runtime.handle().clone(), discovery, config.settings());
    runtime.shutdown_background();
    Ok(())
}
