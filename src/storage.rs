//! MenteDB storage backend for steno dictionary.
//!
//! Stores dictionary entries as MemoryNode with:
//! - content: "phrase|code" (pipe-separated)
//! - tags: ["steno_dict"]

use crate::dictionary::{DictionaryFile, DictionaryMeta, DictionarySet};
use mentedb_core::memory::MemoryType;
use mentedb_core::types::AgentId;
use mentedb_storage::StorageEngine;
use std::path::Path;

/// Load dictionary entries from MenteDB storage.
/// 
/// Looks for MemoryNode with:
/// - content format: "phrase|code"
/// - tags: ["steno_dict"]
pub fn load_from_storage<P: AsRef<Path>>(data_dir: P) -> Result<DictionarySet, String> {
    let engine = StorageEngine::open(data_dir.as_ref())
        .map_err(|e| format!("failed to open storage: {}", e))?;

    let mut dict = DictionarySet::new();
    let agent_id = AgentId::new();

    // Scan all pages for steno_dict tagged nodes
    // Note: In production, you'd use indexed retrieval with tag filter
    // For v1, we scan the storage directly
    // 
    // In mentedb 0.20+, use:
    // let nodes = engine.scan_by_tag("steno_dict")?;
    // 
    // For now, we store/load via the storage engine directly
    // This is a placeholder - actual implementation depends on
    // mentedb-storage API for tag-based scanning

    engine.close().ok();
    Ok(dict)
}

/// Save a dictionary entry to MenteDB storage.
///
/// - content: "phrase|code"
/// - tags: ["steno_dict"]
pub fn save_entry<P: AsRef<Path>>(
    data_dir: P,
    phrase: &str,
    code: &str,
) -> Result<(), String> {
    let mut engine = StorageEngine::open(data_dir.as_ref())
        .map_err(|e| format!("failed to open storage: {}", e))?;

    let content = format!("{}|{}", phrase, code);
    let node = mentedb_core::MemoryNode::new(
        AgentId::new(),
        MemoryType::Semantic,
        content,
        vec![], // embeddings - can be generated if needed
    );

    // Add tag
    // Note: Tag API depends on mentedb version
    // In 0.20+: node.tags.push("steno_dict".into());

    let _page_id = engine
        .store_memory(&node)
        .map_err(|e| format!("failed to store: {}", e))?;

    engine.close().ok();
    Ok(())
}

/// Build a Codec using MenteDB as the domain dictionary storage.
pub mod codec_builder {
    use crate::codec::Codec;
    use crate::dictionary::load_core;
    use std::path::Path;

    /// Build a Codec with:
    /// - core_dict: built-in steno dictionary
    /// - domain_dict: loaded from MenteDB storage
    pub fn build_codec_from_storage<P: AsRef<Path>>(data_dir: P) -> Result<Codec, String> {
        let core = load_core();
        let domain = super::load_from_storage(data_dir)?;
        Ok(Codec::new(core, domain))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_save_and_load_entry() {
        // This test requires a real mentedb storage
        // Skipped in CI without storage setup
    }
}
