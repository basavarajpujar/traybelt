//! Works out which AI model a program has loaded.

use regex_lite::Regex;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static RUNTIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)llama|ollama|vllm|sglang|lmstudio|lm-studio|koboldcpp|whisper|comfyui")
        .unwrap()
});
static MODEL_FILE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\.(gguf|safetensors|ckpt|pth?|onnx)$").unwrap());
static HF_DIR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"models--([^/\\]+?)--([^/\\]+)").unwrap());
static BLOB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"sha256[-:]([0-9a-f]{64})").unwrap());
const FLAGS: [&str; 11] = [
    "--model",
    "-m",
    "--model-path",
    "--model_path",
    "--ckpt",
    "--checkpoint",
    "--model-id",
    "--model_id",
    "-hf",
    "--hf-repo",
    "--hf-model",
];

#[derive(Debug, Clone)]
pub struct OllamaModel {
    pub name: String,
    pub root: PathBuf,
    /// Hashes of the files it is made of; models can share files.
    pub blobs: BTreeSet<String>,
}

pub fn is_runtime(app: &str) -> bool {
    RUNTIME.is_match(app)
}

/// "org/name" for a Hugging Face cache folder.
pub fn hugging_face_name(path: &str) -> Option<String> {
    HF_DIR
        .captures(path)
        .map(|c| format!("{}/{}", &c[1], &c[2]))
}

fn blobs_in(text: &str) -> BTreeSet<String> {
    BLOB.captures_iter(text).map(|c| c[1].to_string()).collect()
}

pub fn ollama_models() -> Vec<OllamaModel> {
    let mut roots: Vec<PathBuf> = std::env::var_os("OLLAMA_MODELS")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    roots.extend(
        [
            "/usr/share/ollama/.ollama/models",
            "/var/lib/ollama/.ollama/models",
            "/var/lib/ollama/models",
        ]
        .map(PathBuf::from),
    );
    roots.extend(dirs::home_dir().map(|h| h.join(".ollama/models")));
    let roots: BTreeSet<PathBuf> = roots.iter().filter_map(|r| r.canonicalize().ok()).collect();
    roots.iter().flat_map(|r| ollama_models_in(r)).collect()
}

pub fn ollama_models_in(root: &Path) -> Vec<OllamaModel> {
    let mut found: HashMap<String, BTreeSet<String>> = HashMap::new();
    for layout in ["manifests", "manifests-v2"] {
        let top = root.join(layout);
        let mut stack = vec![top.clone()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let Ok(relative) = path.strip_prefix(&top) else {
                    continue;
                };
                let parts: Vec<String> = relative
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                if parts.len() < 3 {
                    continue;
                }
                let (tag, folders) = parts.split_last().unwrap();
                let model: Vec<&str> = folders[1..]
                    .iter()
                    .map(String::as_str)
                    .filter(|p| *p != "library")
                    .collect();
                let mut blobs =
                    manifest_blobs(root, &fs::read_to_string(&path).unwrap_or_default(), 0);
                // In the newer layout the manifest is itself a link to a blob.
                if let Ok(target) = fs::read_link(&path) {
                    blobs.extend(blobs_in(&target.to_string_lossy()));
                }
                found
                    .entry(format!("{}:{}", model.join("/"), tag))
                    .or_default()
                    .extend(blobs);
            }
        }
    }
    found
        .into_iter()
        .map(|(name, blobs)| OllamaModel {
            name,
            root: root.to_path_buf(),
            blobs,
        })
        .collect()
}

/// A manifest can list further manifests, which are stored as blobs.
fn manifest_blobs(root: &Path, text: &str, depth: u8) -> BTreeSet<String> {
    let mut out = blobs_in(text);
    if depth < 3 {
        for hash in out.clone() {
            let blob = root.join("blobs").join(format!("sha256-{hash}"));
            if fs::metadata(&blob).is_ok_and(|m| m.len() < 1 << 20) {
                let body = fs::read_to_string(&blob).unwrap_or_default();
                let is_manifest = serde_json::from_str::<Value>(&body)
                    .is_ok_and(|v| v.get("schemaVersion").is_some());
                if is_manifest {
                    out.extend(manifest_blobs(root, &body, depth + 1));
                }
            }
        }
    }
    out
}

/// Model names for each file hash.
pub fn blob_names(models: &[OllamaModel]) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for m in models {
        for b in &m.blobs {
            map.entry(b.clone()).or_default().push(m.name.clone());
        }
    }
    map
}

fn name_model(value: &str, blob_names: &HashMap<String, Vec<String>>) -> Vec<String> {
    if let Some(c) = BLOB.captures(value) {
        return blob_names
            .get(&c[1])
            .cloned()
            .unwrap_or_else(|| vec![format!("unknown Ollama model ({})", &c[1][..12])]);
    }
    if let Some(name) = hugging_face_name(value) {
        return vec![name];
    }
    if MODEL_FILE.is_match(value) || Path::new(value).is_absolute() || value.starts_with(['.', '~'])
    {
        return vec![value
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(value)
            .to_string()];
    }
    vec![value.to_string()]
}

pub fn models_of(
    args: &[String],
    files: &[PathBuf],
    runtime: bool,
    app: &str,
    blob_names: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    let mut names = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        let (flag, value) = match arg.split_once('=') {
            Some((f, v)) => (f, Some(v)),
            None => (arg.as_str(), args.get(i + 1).map(String::as_str)),
        };
        if !FLAGS.contains(&flag) || (flag == "-m" && app.starts_with("python")) {
            continue;
        }
        // "--model opus" on an unrelated program is a remote model, not one in memory.
        if let Some(v) = value.filter(|v| runtime || MODEL_FILE.is_match(v) || BLOB.is_match(v)) {
            names.extend(name_model(v, blob_names));
        }
    }
    for file in files {
        let path = file.to_string_lossy();
        let is_blob = path.contains("/blobs/") && (BLOB.is_match(&path) || HF_DIR.is_match(&path));
        if is_blob || MODEL_FILE.is_match(&path) {
            names.extend(name_model(&path, blob_names));
        }
    }
    let mut seen = BTreeSet::new();
    names.retain(|n| seen.insert(n.clone()));
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_models() {
        let hash = "a".repeat(64);
        let names = HashMap::from([(hash.clone(), vec!["qwen:8b".to_string()])]);
        let run = |args: &[&str], files: &[&str], runtime| {
            let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
            models_of(&args, &files, runtime, "app", &names)
        };
        assert_eq!(
            run(
                &["x", "--model", &format!("/m/blobs/sha256-{hash}")],
                &[],
                true
            ),
            ["qwen:8b"]
        );
        assert_eq!(run(&["x", "--model=org/net"], &[], true), ["org/net"]);
        assert!(run(&["claude", "--model", "opus"], &[], false).is_empty());
        assert_eq!(
            run(
                &[],
                &["/c/hub/models--Org--Net-7B/blobs/abc", "/m/foo.gguf"],
                false
            ),
            ["Org/Net-7B", "foo.gguf"]
        );
    }

    #[test]
    fn reads_nested_ollama_manifests() {
        let dir = tempfile::tempdir().unwrap();
        let (list, child, weights) = ("1".repeat(64), "2".repeat(64), "3".repeat(64));
        let tag_dir = dir.path().join("manifests-v2/ollama.com/library/net");
        fs::create_dir_all(&tag_dir).unwrap();
        fs::create_dir_all(dir.path().join("blobs")).unwrap();
        let text = format!(r#"{{"schemaVersion":2,"manifests":[{{"digest":"sha256:{child}"}}]}}"#);
        fs::write(dir.path().join(format!("blobs/sha256-{list}")), &text).unwrap();
        fs::write(
            dir.path().join(format!("blobs/sha256-{child}")),
            format!(r#"{{"schemaVersion":2,"layers":[{{"digest":"sha256:{weights}"}}]}}"#),
        )
        .unwrap();
        fs::write(tag_dir.join("latest"), &text).unwrap();
        let models = ollama_models_in(dir.path());
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "net:latest");
        assert!(models[0].blobs.contains(&weights));
    }
}
