use std::path::PathBuf;

fn main() {
    let raiz = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let include = raiz.join("ferramentas/ffmpeg-shared/include");
    println!("cargo:rerun-if-changed=src/ffmpeg_bridge.c");
    println!("cargo:rerun-if-changed={}", include.display());
    cc::Build::new().file("src/ffmpeg_bridge.c").include(include).compile("silli_ffmpeg_bridge");
}
