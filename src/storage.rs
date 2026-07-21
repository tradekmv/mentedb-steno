//! MenteDB storage backend for steno dictionary.
//!
//! Stores dictionary entries as MemoryNode with:
//! - content: "phrase|code" (pipe-separated)
//! - tags: ["steno_dict"]
//!
//! # Example
//!
//! ```rust,no_run
//! use mentedb_steno::storage::{load_from_storage, save_entry};
//! use mentedb_steno::codec_builder::build_codec_from_storage;
//!
//! // Save an entry
//! save_entry("./data", "in order to", "→").unwrap();
//!
//! // Build codec from storage
//! let codec = build_codec_from_storage("./data").unwrap();
//! let result = codec.compress("in order to test").unwrap();
//! ```

use crate::dictionary::DictionarySet;
use mentedb_core::memory::MemoryType;
use mentedb_core::types::{AgentId, MemoryId, PageId};
use mentedb_storage::StorageEngine;
use std::path::Path;

const STENO_TAG: &str = "steno_dict";

/// Load dictionary entries from MenteDB storage.
/// 
/// Looks for MemoryNode with:
/// - tags: ["steno_dict"]
/// - content format: "phrase|code" (pipe-separated)
/// 
/// Returns a DictionarySet ready for compression.
pub fn load_from_storage<P: AsRef<Path>>(data_dir: P) -> Result<DictionarySet, String> {
    let engine = StorageEngine::open(data_dir.as_ref())
        .map_err(|e| format!("failed to open storage: {}", e))?;

    let mut dict = DictionarySet::new();

    // Scan all memories and filter by steno_dict tag
    for (memory_id, page_id) in engine.scan_all_memories() {
        match engine.load_memory(page_id) {
            Ok(node) => {
                // Filter by tag
                if !node.tags.contains(&STENO_TAG.to_string()) {
                    continue;
                }

                // Parse "phrase|code" from content
                if let Some((phrase, code)) = parse_entry(&node.content) {
                    dict.entries.insert(phrase, code.clone());
                    dict.reverse.insert(code, phrase);
                }
            }
            Err(e) => {
                eprintln!("warning: failed to load memory {:?}: {}", memory_id, e);
            }
        }
    }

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
    let mut node = mentedb_core::MemoryNode::new(
        AgentId::new(),
        MemoryType::Semantic,
        content,
        vec![], // empty embedding - dictionary entries don't need semantic search
    );
    node.tags.push(STENO_TAG.to_string());

    let page_id = engine
        .store_memory(&node)
        .map_err(|e| format!("failed to store: {}", e))?;

    engine.checkpoint().ok();
    engine.close().ok();

    Ok(())
}

/// Save multiple dictionary entries at once (more efficient).
pub fn save_entries<P: AsRef<Path>>(
    data_dir: P,
    entries: &[(String, String)], // (phrase, code)
) -> Result<(), String> {
    let mut engine = StorageEngine::open(data_dir.as_ref())
        .map_err(|e| format!("failed to open storage: {}", e))?;

    let nodes: Vec<_> = entries
        .iter()
        .map(|(phrase, code)| {
            let content = format!("{}|{}", phrase, code);
            let mut node = mentedb_core::MemoryNode::new(
                AgentId::new(),
                MemoryType::Semantic,
                content,
                vec![],
            );
            node.tags.push(STENO_TAG.to_string());
            node
        })
        .collect();

    engine
        .store_memory_batch(&nodes)
        .map_err(|e| format!("failed to store batch: {}", e))?;

    engine.checkpoint().ok();
    engine.close().ok();

    Ok(())
}

/// Parse "phrase|code" format from content.
fn parse_entry(content: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = content.splitn(2, '|').collect();
    if parts.len() == 2 {
        Some((parts[0].to_string(), parts[1].to_string()))
    } else {
        None
    }
}

/// Delete a dictionary entry by phrase.
pub fn delete_entry<P: AsRef<Path>>(
    data_dir: P,
    phrase: &str,
) -> Result<(), String> {
    let mut engine = StorageEngine::open(data_dir.as_ref())
        .map_err(|e| format!("failed to open storage: {}", e))?;

    // Find the entry
    for (_memory_id, page_id) in engine.scan_all_memories() {
        if let Ok(node) = engine.load_memory(page_id) {
            if node.tags.contains(&STENO_TAG.to_string()) {
                if let Some((p, _)) = parse_entry(&node.content) {
                    if p == phrase {
                        engine.delete_memory(page_id)
                            .map_err(|e| format!("failed to delete: {}", e))?;
                        engine.checkpoint().ok();
                        engine.close().ok();
                        return Ok(());
                    }
                }
            }
        }
    }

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
        let domain = crate::storage::load_from_storage(data_dir)?;
        Ok(Codec::new(core, domain))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_parse_entry() {
        assert_eq!(
            parse_entry("in order to|→"),
            Some(("in order to".to_string(), "→".to_string()))
        );
        assert_eq!(
            parse_entry("machine learning model|mlm"),
            Some(("machine learning model".to_string(), "mlm".to_string()))
        );
        assert_eq!(parse_entry("invalid"), None);
        assert_eq!(parse_entry(""), None);
    }

    #[test]
    fn test_save_and_load_entry() {
        let temp_dir = TempDir::new().unwrap();
        
        // Save an entry
        save_entry(temp_dir.path(), "click_count", "cc").unwrap();
        
        // Load and verify
        let dict = load_from_storage(temp_dir.path()).unwrap();
        assert_eq!(dict.entries.get("click_count"), Some(&"cc".to_string()));
        assert_eq!(dict.reverse.get("cc"), Some(&"click_count".to_string()));
    }

    #[test]
    fn test_save_entries_batch() {
        let temp_dir = TempDir::new().unwrap();
        
        let entries = vec![
            ("click_count".to_string(), "cc".to_string()),
            ("click_unique".to_string(), "cu".to_string()),
            ("neural network".to_string(), "nn".to_string()),
        ];
        
        save_entries(temp_dir.path(), &entries).unwrap();
        
        let dict = load_from_storage(temp_dir.path()).unwrap();
        assert_eq!(dict.entries.len(), 3);
        assert_eq!(dict.entries.get("click_count"), Some(&"cc".to_string()));
    }

    #[test]
    fn test_delete_entry() {
        let temp_dir = TempDir::new().unwrap();
        
        save_entry(temp_dir.path(), "test phrase", "tp").unwrap();
        
        let dict = load_from_storage(temp_dir.path()).unwrap();
        assert_eq!(dict.entries.get("test phrase"), Some(&"tp".to_string()));
        
        delete_entry(temp_dir.path(), "test phrase").unwrap();
        
        let dict = load_from_storage(temp_dir.path()).unwrap();
        assert_eq!(dict.entries.get("test phrase"), None);
    }
}
