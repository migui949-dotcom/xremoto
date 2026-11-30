// El FFmpeg estático (ffmpeg/out) necesita libva para VAAPI; NVDEC carga libcuda en tiempo de ejecución.
fn main() {
    let portable = std::env::var_os("CARGO_FEATURE_PORTABLE").is_some();
    for l in ["va-drm", "va"] {
        println!("cargo:rustc-link-arg=-l{l}");
    }
    // En el binario portable libatomic va dentro (no todas las distros la instalan).
    println!("cargo:rustc-link-arg=-l{}", if portable { ":libatomic.a" } else { "atomic" });
}
