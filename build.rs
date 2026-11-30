// El FFmpeg estático (ffmpeg/out) necesita libva para VAAPI; NVDEC carga libcuda en tiempo de ejecución.
fn main() {
    for l in ["va-drm", "va", "atomic"] {
        println!("cargo:rustc-link-arg=-l{l}");
    }
}
