//! Компілює розмітку Slint разом із програмою й вшиває значок в exe. Іконки й шрифти
//! вшиваються в exe: програма — один файл без супутніх тек.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles)
        // `ui/std-widgets-impl.slint` stands in for Slint's own file.
        .with_include_paths(vec!["ui".into()]);
    slint_build::compile_with_config("ui/main.slint", config).expect("розмітка Slint має компілюватися");
    embed_exe_icon();
}

/// Ресурси зі значками exe: темна плитка (id 1) — значок файла в Провіднику, світла (id 2) — для ярликів у світлій темі. `windres` не вміє шляхів із кирилицею, тому вхідні
/// файли спершу копіюються в `OUT_DIR` (ASCII).
fn embed_exe_icon() {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo задає OUT_DIR"));
    for name in ["opti.rc", "eye-tile-dark.ico", "eye-tile-light.ico"] {
        println!("cargo:rerun-if-changed=assets/{name}");
        std::fs::copy(format!("assets/{name}"), out.join(name)).expect("файл ресурсу має копіюватися в OUT_DIR");
    }
    // x86 and ARM64 are built with llvm-mingw, whose windres writes an object for its own target.
    let tools: &[&str] = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => &["i686-w64-mingw32-windres"],
        Ok("aarch64") => &["aarch64-w64-mingw32-windres"],
        _ => &["windres", "x86_64-w64-mingw32-windres"],
    };
    let (mut found, mut failure) = (false, None);
    for &tool in tools {
        let run = Command::new(tool)
            .current_dir(&out)
            .args(["--input", "opti.rc", "--output", "opti-res.o", "--output-format=coff"])
            .status();
        match run {
            Ok(status) if status.success() => {
                (found, failure) = (true, None);
                break;
            }
            Ok(status) => (found, failure) = (true, Some(format!("{tool}: {status}"))),
            Err(_) => {}
        }
    }
    if !found {
        panic!("windres не знайдено ({tools:?}): для x64 — з MSYS2 (C:\\msys64\\ucrt64\\bin), для x86 і ARM64 — з llvm-mingw у PATH");
    }
    if let Some(reason) = failure {
        panic!("windres завершився з помилкою: {reason}");
    }
    println!("cargo:rustc-link-arg-bins={}", out.join("opti-res.o").display());
}
