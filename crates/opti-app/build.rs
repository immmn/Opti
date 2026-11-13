//! Компілює розмітку Slint разом із програмою. Іконки й шрифти вшиваються в exe:
//! програма — один файл без супутніх тек.

fn main() {
    let config = slint_build::CompilerConfiguration::new().embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/main.slint", config).expect("розмітка Slint має компілюватися");
}
