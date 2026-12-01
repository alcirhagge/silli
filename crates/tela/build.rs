fn main() {
    let raiz =
        std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let ffmpeg_include = raiz.join("ferramentas/ffmpeg-shared/include");
    println!("cargo:rerun-if-changed=src/ffmpeg_bridge.c");
    println!("cargo:rerun-if-changed={}", ffmpeg_include.display());
    println!("cargo:rerun-if-changed=src/mf_encoder.cpp");
    println!("cargo:rerun-if-changed=src/wasapi_audio.cpp");
    println!("cargo:rerun-if-changed=src/windows_service.cpp");

    let icone = raiz.join("silli/icones/silli.ico");
    println!("cargo:rerun-if-changed={}", icone.display());

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon(icone.to_str().expect("caminho do ícone"))
            .set("ProductName", "silli")
            .set("FileDescription", "silli")
            .set_language(0x0416)
            .compile()
            .expect("ícone do silli.exe");

        cc::Build::new()
            .file("src/ffmpeg_bridge.c")
            .include(ffmpeg_include)
            .compile("silli_ffmpeg_bridge");

        cc::Build::new()
            .cpp(true)
            .file("src/mf_encoder.cpp")
            .file("src/wasapi_audio.cpp")
            .file("src/windows_service.cpp")
            .flag_if_supported("/std:c++17")
            .flag_if_supported("/EHsc")
            .flag_if_supported("/utf-8")
            .compile("silli_mf_encoder");

        for library in [
            "mfplat", "mf", "mfuuid", "ole32", "oleaut32", "d3d11", "dxgi", "dxguid", "uuid",
            "advapi32", "userenv", "wtsapi32", "shell32", "user32",
        ] {
            println!("cargo:rustc-link-lib={library}");
        }
    }
}
