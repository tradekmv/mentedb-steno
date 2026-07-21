use steno::build_codec;
use steno::learn::{UsageStats, suggest_code};
use steno::config::usage_path;
use rmcp::{
    handler::server::{wrapper::Parameters, ServerHandler},
    model::{ServerInfo, ServerCapabilities},
    schemars,
    tool,
    tool_router,
    tool_handler,
    service::ServiceExt,
    transport::stdio,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
struct TextParams {
    #[schemars(description = "Text to process")]
    text: String,
}

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
struct LearnParams {
    #[schemars(description = "Corpus text to learn phrases from")]
    text: Option<String>,
    #[schemars(description = "Path to file or directory to learn from (recursively reads .py, .rs, .go, .toml, .md files)")]
    path: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
struct SuggestParams {
    #[schemars(description = "Minimum occurrence count for suggestions")]
    min_count: Option<u64>,
    #[schemars(description = "Maximum number of suggestions to return")]
    top_n: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
struct DictAddParams {
    #[schemars(description = "Phrase to compress")]
    phrase: String,
    #[schemars(description = "Short code to replace it with")]
    code: String,
}

#[derive(Clone)]
struct ToolServer;

fn get_personal_dict_path() -> std::path::PathBuf {
    steno::config::config_dir().join("personal.toml")
}

fn read_personal_dict() -> std::collections::HashMap<String, String> {
    let path = get_personal_dict_path();
    if !path.exists() {
        return std::collections::HashMap::new();
    }
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return std::collections::HashMap::new(),
    };
    let table: toml::Table = match toml::from_str(&content) {
        Ok(t) => t,
        Err(_) => return std::collections::HashMap::new(),
    };
    let entries = match table.get("entries").and_then(|e| e.as_table()) {
        Some(e) => e,
        None => return std::collections::HashMap::new(),
    };
    entries
        .iter()
        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
        .collect()
}

fn write_personal_dict(entries: &std::collections::HashMap<String, String>) -> Result<(), String> {
    let path = get_personal_dict_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut table = toml::Table::new();
    let mut meta = toml::Table::new();
    meta.insert("name".into(), toml::Value::String("personal".into()));
    meta.insert("description".into(), toml::Value::String("Personal custom entries".into()));
    meta.insert("author".into(), toml::Value::String("aikmv-agent".into()));
    meta.insert("version".into(), toml::Value::String("1.0.0".into()));
    table.insert("meta".into(), toml::Value::Table(meta));
    let entries_table: toml::Table = entries
        .iter()
        .map(|(k, v)| (k.clone(), toml::Value::String(v.clone())))
        .collect();
    table.insert("entries".into(), toml::Value::Table(entries_table));
    let content = toml::to_string_pretty(&table).map_err(|e| e.to_string())?;
    std::fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(())
}

#[tool_router]
impl ToolServer {
    #[tool(name = "compress", description = "Compress text to reduce LLM token usage (20-70% savings)")]
    fn compress(
        &self,
        Parameters(TextParams { text }): Parameters<TextParams>,
    ) -> String {
        let codec = build_codec();
        match codec.compress(&text) {
            Ok(out) => format!(
                "{}\n\n<!-- steno: {:.1}% saved ({} → {} chars) -->",
                out.text, out.ratio(), out.original_len, out.compressed_len
            ),
            Err(e) => format!("error: {}", e),
        }
    }

    #[tool(name = "decompress", description = "Restore compressed text to original")]
    fn decompress(
        &self,
        Parameters(TextParams { text }): Parameters<TextParams>,
    ) -> String {
        let codec = build_codec();
        match codec.decompress(&text) {
            Ok(original) => original,
            Err(e) => format!("error: {}", e),
        }
    }

    #[tool(name = "stats", description = "Show compression stats without modifying text")]
    fn stats(
        &self,
        Parameters(TextParams { text }): Parameters<TextParams>,
    ) -> String {
        let codec = build_codec();
        match codec.compress(&text) {
            Ok(out) => format!(
                "original:   {} chars\ncompressed: {} chars\nsaved:      {:.1}%",
                out.original_len, out.compressed_len, out.ratio()
            ),
            Err(e) => format!("error: {}", e),
        }
    }

    #[tool(name = "learn", description = "Learn phrases from corpus text to build personalized compression dictionary")]
    fn learn(
        &self,
        Parameters(LearnParams { text, path }): Parameters<LearnParams>,
    ) -> String {
        let mut input_text = String::new();

        // Collect text from path if provided
        if let Some(p) = path {
            let path = std::path::Path::new(&p);
            if !path.exists() {
                return format!("error: path does not exist: {}", p);
            }

            let extensions = ["py", "rs", "go", "toml", "md", "txt", "json", "yaml", "yml", "sql", "js", "ts", "jsx", "tsx"];

            if path.is_dir() {
                let mut count = 0;
                for ext in &extensions {
                    if let Ok(entries) = glob::glob(&format!("{}/**/*.{}", p, ext)) {
                        for entry in entries.flatten() {
                            if let Ok(content) = std::fs::read_to_string(&entry) {
                                input_text.push_str(&content);
                                input_text.push('\n');
                                count += 1;
                            }
                        }
                    }
                }
                if count == 0 {
                    return format!("no supported files found in: {}", p);
                }
            } else if let Some(ext) = path.extension() {
                let ext_str = ext.to_string_lossy().to_lowercase();
                if extensions.contains(&ext_str.as_str()) {
                    if let Ok(content) = std::fs::read_to_string(path) {
                        input_text = content;
                    } else {
                        return format!("error: could not read file: {}", p);
                    }
                } else {
                    return format!("error: unsupported file extension: {}. supported: {:?}", ext_str, extensions);
                }
            } else {
                // Try reading as text anyway
                if let Ok(content) = std::fs::read_to_string(path) {
                    input_text = content;
                } else {
                    return format!("error: could not read file: {}", p);
                }
            }
        }

        // Use provided text if path not provided
        if input_text.is_empty() {
            if let Some(t) = text {
                input_text = t;
            }
        }

        if input_text.is_empty() {
            return "error: no text provided. provide text= or path= parameter".to_string();
        }

        let usage_path = usage_path();
        let _ = std::fs::create_dir_all(usage_path.parent().unwrap_or(&std::path::PathBuf::from(".")));

        let mut stats = UsageStats::load(&usage_path);
        let before = stats.total_phrases();
        stats.learn_text(&input_text);
        let after = stats.total_phrases();
        stats.save(&usage_path);

        format!(
            "learned:    {} chars\ntracked:    {} total (+{} new)\nstored:     {}\nnext:       use steno_suggest to see top phrases for your dictionary",
            input_text.len(), after, after.saturating_sub(before), usage_path.display()
        )
    }

    #[tool(name = "suggest", description = "Show top learned phrases with suggested short codes")]
    fn suggest(
        &self,
        Parameters(SuggestParams { min_count, top_n }): Parameters<SuggestParams>,
    ) -> String {
        let min = min_count.unwrap_or(3);
        let top = top_n.unwrap_or(20);

        let stats_path = usage_path();
        if !stats_path.exists() {
            return "no usage data yet. run steno_learn first".to_string();
        }

        let stats = UsageStats::load(&stats_path);
        if stats.total_phrases() == 0 {
            return "no phrases tracked yet".to_string();
        }

        let codec = build_codec();
        let dict = &codec.core_dict;

        let suggestions = stats.suggestions(dict, top, min);
        if suggestions.is_empty() {
            return format!(
                "no phrases meet threshold (min={}). learn more text or lower --min_count",
                min
            );
        }

        let mut existing: HashSet<String> = dict.entries.values().cloned().collect();
        for v in read_personal_dict().values() {
            existing.insert(v.clone());
        }

        let mut lines = vec![
            format!("{:<45} {:>6}  {}", "Phrase", "Uses", "Suggested code"),
            "-".repeat(65),
        ];

        for (phrase, count) in suggestions {
            let code = suggest_code(&phrase, &existing);
            existing.insert(code.clone());
            lines.push(format!("{:<45} {:>6}  {}", phrase, count, code));
        }

        lines.push(format!(
            "\nadd all:   use steno_dict_add with {{phrase, code}} for each entry"
        ));
        lines.join("\n")
    }

    #[tool(name = "dict_add", description = "Add a phrase→code entry to the personal compression dictionary")]
    fn dict_add(
        &self,
        Parameters(DictAddParams { phrase, code }): Parameters<DictAddParams>,
    ) -> String {
        let mut entries = read_personal_dict();
        entries.insert(phrase.clone(), code.clone());

        match write_personal_dict(&entries) {
            Ok(_) => {
                let path = get_personal_dict_path();
                format!("added: {} → {}\nfile: {}", phrase, code, path.display())
            }
            Err(e) => format!("error: {}", e),
        }
    }
}

#[tool_handler(name = "aikmv-agent", version = "1.0.0")]
impl ServerHandler for ToolServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo::new(
            ServerCapabilities::builder()
                .enable_tools()
                .build(),
        )
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    ToolServer.serve(stdio()).await?.waiting().await?;
    Ok(())
}
