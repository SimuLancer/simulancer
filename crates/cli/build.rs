//! Builds the templates into the program: every file of every folder in
//! `examples/templates/` (#267), listed in `$OUT_DIR/template_files.rs` as
//! `(template id, [(path in the project, bytes)])`, folders and files sorted.

use std::fs;
use std::path::{Path, PathBuf};

fn files(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .expect("a template folder")
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap().to_str().expect("a UTF-8 name");
        if name.starts_with('.') {
            continue;
        }
        let inside = format!("{prefix}{name}");
        if path.is_dir() {
            files(&path, &format!("{inside}/"), out);
        } else {
            out.push((inside, path));
        }
    }
}

fn main() {
    // Read when the script runs, not when it's compiled: a build script can be
    // shared by checkouts of the same package in other folders (worktrees with
    // one CARGO_TARGET_DIR), and each must embed its own templates.
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let root = Path::new(&manifest).join("../../examples/templates");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut folders: Vec<PathBuf> = fs::read_dir(&root)
        .expect("examples/templates")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    folders.sort();
    let mut code = String::from(
        "/// Each template's files: (path in the project, bytes).\npub type Files = &'static [(&'static str, &'static [u8])];\npub static TEMPLATE_FILES: &[(&str, Files)] = &[\n",
    );
    for folder in folders {
        let id = folder.file_name().unwrap().to_str().unwrap();
        let mut list = Vec::new();
        files(&folder, "", &mut list);
        code.push_str(&format!("    ({id:?}, &[\n"));
        for (inside, path) in list {
            let path = path.canonicalize().unwrap();
            code.push_str(&format!(
                "        ({inside:?}, include_bytes!({:?})),\n",
                path.display().to_string()
            ));
        }
        code.push_str("    ]),\n");
    }
    code.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("template_files.rs");
    fs::write(out, code).unwrap();
}
