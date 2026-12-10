fn main() {
    // The binding command list includes development-only commands, so the
    // export only exists in debug builds.
    #[cfg(debug_assertions)]
    heron_desktop_lib::export_bindings();
    #[cfg(not(debug_assertions))]
    {
        eprintln!(
            "export_bindings requires a debug build: the command list includes development-only commands",
        );
        std::process::exit(1);
    }
}
