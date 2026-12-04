//! Incrusta el ícono de la pluma en el .exe de Windows (barra de tareas, Explorador, Alt+Tab).

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "LiteLauncher");
        res.set("FileDescription", "LiteLauncher");
        if let Err(e) = res.compile() {
            println!("cargo:warning=no se pudo incrustar el ícono: {e}");
        }
    }
}
