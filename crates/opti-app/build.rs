//! Компілює розмітку Slint разом із програмою й вшиває значок в exe. Іконки й шрифти
//! вшиваються в exe: програма — один файл без супутніх тек.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let config = slint_build::CompilerConfiguration::new().embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/main.slint", config).expect("розмітка Slint має компілюватися");
    embed_exe_icon();
}

/// Ресурс із значком exe для Провідника. `windres` не вміє шляхів із кирилицею, тому вхідні
/// файли спершу копіюються в `OUT_DIR` (ASCII).
fn embed_exe_icon() {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo задає OUT_DIR"));
    for name in ["opti.rc", "eye-tile-dark.ico"] {
        println!("cargo:rerun-if-changed=assets/{name}");
        std::fs::copy(format!("assets/{name}"), out.join(name)).expect("файл ресурсу має копіюватися в OUT_DIR");
    }
    let ran = ["windres", "x86_64-w64-mingw32-windres"].into_iter().any(|tool| {
        Command::new(tool)
            .current_dir(&out)
            .args(["--input", "opti.rc", "--output", "opti-res.o", "--output-format=coff"])
            .status()
            .is_ok_and(|status| status.success())
    });
    if !ran {
        panic!("потрібен windres з MSYS2 (C:\\msys64\\ucrt64\\bin) у PATH");
    }
    println!("cargo:rustc-link-arg-bins={}", out.join("opti-res.o").display());
}
