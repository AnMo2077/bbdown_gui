use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let repository_root = manifest_dir
        .parent()
        .expect("native directory should be inside repository");
    println!("cargo:rerun-if-changed={}", repository_root.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("out dir"));
    let destination = out_dir.join("portable_assets.rs");

    if env::var_os("CARGO_FEATURE_PORTABLE").is_none() {
        fs::write(
            destination,
            "struct EmbeddedFile { name: &'static str, size: u64 }\nconst EMBEDDED: &[EmbeddedFile] = &[];\n",
        )
        .expect("write empty portable asset list");
        return;
    }

    let mut files: Vec<PathBuf> = [
        "BBDown.exe",
        "ffmpeg.exe",
        "aria2c.exe",
        "curl.exe",
        "curl-ca-bundle.crt",
    ]
    .iter()
    .map(|name| repository_root.join(name))
    .collect();

    let mut dlls: Vec<PathBuf> = fs::read_dir(repository_root)
        .expect("read repository root")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("dll"))
        })
        .collect();
    dlls.sort();
    files.extend(dlls);

    let missing: Vec<String> = files
        .iter()
        .filter(|path| !path.is_file())
        .map(|path| path.display().to_string())
        .collect();
    if !missing.is_empty() {
        panic!("portable build assets are missing: {}", missing.join(", "));
    }

    let mut source = String::from(
        "struct EmbeddedFile { name: &'static str, size: u64 }\nconst EMBEDDED: &[EmbeddedFile] = &[\n",
    );
    for path in files {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("valid UTF-8 asset file name");
        let size = fs::metadata(&path)
            .unwrap_or_else(|error| panic!("read asset metadata {}: {error}", path.display()))
            .len();
        println!("cargo:rerun-if-changed={}", path.display());
        source.push_str(&format!(
            "    EmbeddedFile {{ name: {name:?}, size: {size} }},\n"
        ));
    }
    source.push_str("];\n");
    fs::write(destination, source).expect("write portable asset list");
}
