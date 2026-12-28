#![windows_subsystem = "windows"]
fn main() {
    // anything that goes wrong is written down, so it can be looked at later
    std::panic::set_hook(Box::new(|i| {
        let d = std::env::var_os("FEATHERKEY_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| dirs::data_dir().map(|d| d.join("Featherkey")))
            .unwrap_or_default();
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(
            d.join("crash.txt"),
            format!(
                "Featherkey {}\n{i}\n{}",
                env!("CARGO_PKG_VERSION"),
                std::backtrace::Backtrace::force_capture()
            ),
        );
        eprintln!("{i}");
    }));
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::Media::timeBeginPeriod(1);
    }
    if let Err(e) = featherkey::app::run() {
        eprintln!("{e}");
        #[cfg(windows)]
        {
            rfd::MessageDialog::new()
                .set_title("Featherkey could not start")
                .set_description(e)
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
    }
}
