//! The models the chat offers, and where their files are kept.

use std::path::PathBuf;

/// How a model expects a conversation to be written down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Qwen,
    Gemma,
    GptOss,
}

/// A model file on Hugging Face, pinned to one revision so its checksum stays right.
#[derive(Debug, PartialEq, Eq)]
pub struct Model {
    /// The name in the config file.
    pub id: &'static str,
    pub name: &'static str,
    pub detail: &'static str,
    pub(super) repo: &'static str,
    pub(super) revision: &'static str,
    pub file: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    /// The least memory (GB) a computer should have for it.
    pub memory: u64,
    /// How many tokens of conversation it's given room for; more takes more memory.
    pub context: u32,
    pub family: Family,
}

pub const MODELS: &[Model] = &[
    Model {
        id: "qwen3.5-4b",
        name: "Qwen 3.5 4B",
        detail: "Small and fast",
        repo: "unsloth/Qwen3.5-4B-GGUF",
        revision: "e87f176479d0855a907a41277aca2f8ee7a09523",
        file: "Qwen3.5-4B-Q4_K_M.gguf",
        size: 2_740_937_888,
        sha256: "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
        memory: 8,
        context: 16384,
        family: Family::Qwen,
    },
    Model {
        id: "qwen3.5-9b",
        name: "Qwen 3.5 9B",
        detail: "Balanced",
        repo: "unsloth/Qwen3.5-9B-GGUF",
        revision: "3885219b6810b007914f3a7950a8d1b469d598a5",
        file: "Qwen3.5-9B-Q4_K_M.gguf",
        size: 5_680_522_464,
        sha256: "03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8",
        memory: 16,
        context: 16384,
        family: Family::Qwen,
    },
    Model {
        id: "gemma4-12b",
        name: "Gemma 4 12B",
        detail: "Better answers, slower",
        repo: "unsloth/gemma-4-12b-it-GGUF",
        revision: "fc034cfff751157913579611efad8462ac1be606",
        file: "gemma-4-12b-it-Q4_K_M.gguf",
        size: 7_121_861_440,
        sha256: "0a270ec9fe6b34f4a0d33992b6135117b484ebc4766ab76b51d4ae8c457e4c42",
        memory: 16,
        context: 8192,
        family: Family::Gemma,
    },
    Model {
        id: "gpt-oss-20b",
        name: "gpt-oss 20B",
        detail: "Thinks before it answers",
        repo: "unsloth/gpt-oss-20b-GGUF",
        revision: "d449b42d93e1c2c7bda5312f5c25c8fb91dfa9b4",
        file: "gpt-oss-20b-Q4_K_M.gguf",
        size: 11_624_759_488,
        sha256: "c27536640e410032865dc68781d80a08b98f8db5e93575919af8ccc0568aeb4f",
        memory: 24,
        context: 16384,
        family: Family::GptOss,
    },
];

impl Model {
    pub fn find(id: &str) -> Option<&'static Model> {
        MODELS.iter().find(|m| m.id == id)
    }

    /// The model to suggest on a computer with `memory` GB.
    pub fn suggested(memory: u64) -> &'static Model {
        let id = if memory >= 24 {
            "gemma4-12b"
        } else if memory >= 16 {
            "qwen3.5-9b"
        } else {
            "qwen3.5-4b"
        };
        Model::find(id).unwrap_or(&MODELS[0])
    }

    pub fn url(&self) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            self.repo, self.revision, self.file
        )
    }

    /// Where its file is, or goes.
    pub fn path(&self) -> Option<PathBuf> {
        dir().map(|d| d.join(self.file))
    }

    /// Its file is complete: a download gets this name only once it was checked.
    pub fn downloaded(&self) -> bool {
        self.path().is_some_and(|p| p.is_file())
    }
}

/// The folder for model files, outside of any workspace. `HAKO_MODELS` overrides it.
pub fn dir() -> Option<PathBuf> {
    match std::env::var_os("HAKO_MODELS") {
        Some(p) => Some(PathBuf::from(p)),
        None => dirs::data_local_dir().map(|d| d.join("hako").join("models")),
    }
}

/// "2.7 GB"
pub fn size_label(bytes: u64) -> String {
    match bytes as f64 / 1e9 {
        gb if gb >= 1.0 => format!("{gb:.1} GB"),
        gb => format!("{:.0} MB", gb * 1000.0),
    }
}

/// This computer's memory in GB, when it can be told.
pub fn memory() -> Option<u64> {
    let bytes = memory_bytes()?;
    // Firmware keeps some for itself, so round up to what was sold.
    Some(bytes.div_ceil(1 << 30))
}

#[cfg(target_os = "macos")]
fn memory_bytes() -> Option<u64> {
    let out = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()?;
    String::from_utf8(out.stdout).ok()?.trim().parse().ok()
}

#[cfg(windows)]
fn memory_bytes() -> Option<u64> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetPhysicallyInstalledSystemMemory(kilobytes: *mut u64) -> i32;
    }
    let mut kb = 0;
    // SAFETY: the function only writes the one number it's given a pointer to.
    let ok = unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) };
    (ok != 0).then_some(kb * 1024)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn memory_bytes() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_is_consistent() {
        for (i, m) in MODELS.iter().enumerate() {
            assert_eq!(Model::find(m.id), Some(m));
            assert!(MODELS[..i].iter().all(|o| o.file != m.file));
            assert_eq!((m.sha256.len(), m.revision.len()), (64, 40));
            assert!(m.url().starts_with("https://huggingface.co/"));
        }
        for memory in [4, 8, 16, 24, 64] {
            let m = Model::suggested(memory);
            assert!(m.memory <= memory.max(8));
        }
        assert!(memory().is_some_and(|m| m > 0));
        assert_eq!(size_label(2_740_937_888), "2.7 GB");
        assert_eq!(size_label(5_200_000), "5 MB");
    }
}
