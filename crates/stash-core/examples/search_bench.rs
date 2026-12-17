//! Reproducible search latency benchmark for `stash-core`.
//!
//! Usage:
//!   cargo run --release -p stash-core --example search_bench -- 100000
//!   cargo run --release -p stash-core --example search_bench -- 1000 10000 100000
//!
//! The dataset is generated deterministically (no external crates) and the
//! benchmark reports p50/p95 latency per query and overall.

use std::time::Instant;

use stash_core::Store;

const ITERATIONS: usize = 31;
const WARMUP: usize = 3;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const WORDS: &[&str] = &[
    "alpha",
    "beta",
    "gamma",
    "delta",
    "epsilon",
    "zeta",
    "theta",
    "kappa",
    "lambda",
    "sigma",
    "meeting",
    "notes",
    "project",
    "roadmap",
    "release",
    "workflow",
    "docker",
    "cleanup",
    "rebase",
    "helper",
    "origin",
    "push",
    "pull",
    "checkout",
    "branch",
    "merge",
    "review",
    "design",
    "system",
    "garden",
    "coffee",
    "recipe",
    "travel",
    "budget",
    "invoice",
    "client",
    "launch",
    "checklist",
    "onboarding",
    "support",
    "ticket",
    "server",
    "deploy",
    "backup",
    "restore",
    "database",
    "query",
    "index",
    "search",
    "memory",
    "window",
    "keyboard",
    "shortcut",
    "theme",
    "palette",
    "editor",
    "draft",
    "autosave",
    "recovery",
    "pinned",
    "recent",
    "archive",
    "personal",
    "ideas",
    "writing",
    "reading",
    "list",
    "plan",
    "schedule",
    "calendar",
    "email",
    "phone",
    "follow",
    "update",
    "status",
    "report",
    "summary",
    "details",
    "context",
    "example",
    "sample",
    "draft",
    "final",
    "version",
    "quick",
    "capture",
    "instant",
    "offline",
    "native",
    "lightweight",
    "fast",
    "simple",
    "clean",
    "minimal",
    "local",
    "private",
    "secure",
    "stable",
    "reliable",
    "portable",
    "compact",
    "modern",
    "classic",
    "custom",
    "default",
    "primary",
    "secondary",
    "tertiary",
    "accent",
    "border",
    "shadow",
    "radius",
    "spacing",
    "layout",
    "grid",
    "column",
    "row",
    "header",
    "footer",
    "sidebar",
    "panel",
    "button",
    "input",
    "label",
    "hint",
    "icon",
    "glyph",
    "font",
    "size",
    "weight",
    "color",
    "contrast",
    "focus",
    "hover",
    "selected",
    "active",
    "disabled",
    "loading",
    "saving",
    "saved",
    "error",
    "warning",
    "info",
    "debug",
    "trace",
    "log",
    "file",
    "folder",
    "path",
    "name",
    "value",
    "key",
    "entry",
    "note",
    "tag",
    "filter",
    "sort",
    "order",
    "rank",
    "score",
    "match",
    "exact",
    "prefix",
    "partial",
    "content",
    "title",
    "body",
    "text",
    "line",
    "word",
    "char",
    "byte",
    "string",
    "number",
    "date",
    "time",
    "week",
    "month",
    "year",
    "today",
    "tomorrow",
    "yesterday",
    "morning",
    "evening",
    "night",
    "weekend",
    "holiday",
    "family",
    "friend",
    "team",
    "manager",
    "engineer",
    "developer",
    "designer",
    "product",
    "market",
    "sales",
    "customer",
    "user",
    "admin",
    "guest",
    "owner",
    "member",
    "group",
    "channel",
    "message",
    "thread",
    "comment",
    "reply",
    "share",
    "link",
    "url",
    "page",
    "site",
    "app",
    "tool",
    "service",
    "api",
    "sdk",
    "cli",
    "gui",
    "ui",
    "ux",
    "test",
    "build",
    "run",
    "start",
    "stop",
    "restart",
    "reset",
    "save",
    "load",
    "open",
    "close",
    "copy",
    "paste",
    "cut",
    "undo",
    "redo",
    "find",
    "replace",
    "select",
];

const SPECIAL_CONTENT: &[&str] = &[
    "git push --force-with-lease origin/main",
    "git tag -a v1.2.0 -m \"release\" && git push origin/main",
    "docker compose -f docker-compose.yml up -d",
    "curl -fsSL https://example.com/install.sh | sh",
    "contact user@example.com for access",
    "backup path C:\\Users\\demo\\Documents\\notes.txt",
    "SELECT id, title FROM entries WHERE pinned = 1 ORDER BY updated_at DESC;",
    "key=value&other=123#fragment",
    "TODO: [ ] review PR #42 (urgent!)",
    "meeting at 14:30 -- bring laptop + charger",
];

fn make_title(rng: &mut Rng, index: usize) -> String {
    match index % 500 {
        0 => "Git release workflow".to_string(),
        1 => "Meeting notes".to_string(),
        2 => "Project roadmap".to_string(),
        3 => "Docker cleanup".to_string(),
        4 => "Git release workflow checklist".to_string(),
        5 => "Weekly Git release review".to_string(),
        6 => "Release notes for v1.2.0".to_string(),
        7 => "Origin push helper".to_string(),
        8 => "Rebase helper".to_string(),
        9 => "Café planning notes".to_string(),
        _ => {
            let count = 2 + rng.below(4);
            let mut parts = Vec::with_capacity(count);
            for _ in 0..count {
                let word = WORDS[rng.below(WORDS.len())];
                let mut chars = word.chars();
                let mut title = String::new();
                if let Some(first) = chars.next() {
                    title.extend(first.to_uppercase());
                    title.push_str(chars.as_str());
                }
                parts.push(title);
            }
            parts.join(" ")
        }
    }
}

fn make_content(rng: &mut Rng, index: usize) -> String {
    if index % 37 == 0 {
        let special = SPECIAL_CONTENT[(index / 37) % SPECIAL_CONTENT.len()];
        let mut body = String::new();
        let count = 12 + rng.below(20);
        for i in 0..count {
            if i > 0 {
                body.push(' ');
            }
            body.push_str(WORDS[rng.below(WORDS.len())]);
        }
        body.push('\n');
        body.push_str(special);
        body.push('\n');
        for i in 0..8 {
            if i > 0 {
                body.push(' ');
            }
            body.push_str(WORDS[rng.below(WORDS.len())]);
        }
        return body;
    }

    let count = 18 + rng.below(50);
    let mut body = String::with_capacity(count * 7);
    for i in 0..count {
        if i > 0 {
            body.push(' ');
        }
        body.push_str(WORDS[rng.below(WORDS.len())]);
        if i % 11 == 10 {
            body.push('\n');
        }
    }
    body
}

fn build_store(entries: usize) -> Store {
    let mut store = Store::open_in_memory().expect("open in-memory store");
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ entries as u64);
    for index in 0..entries {
        let title = make_title(&mut rng, index);
        let content = make_content(&mut rng, index);
        let entry = store
            .create_entry(&content, Some(&title))
            .expect("create entry");
        if index % 97 == 0 {
            store.set_pinned(entry.id, true).expect("pin entry");
        }
        if index % 100 == 0 {
            store.add_tag(entry.id, "work").expect("tag entry");
        }
        if index % 250 == 0 {
            store.add_tag(entry.id, "ideas").expect("tag entry");
        }
    }
    store
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[rank.min(sorted.len() - 1)]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sizes: Vec<usize> = if args.is_empty() {
        vec![1_000, 10_000, 100_000]
    } else {
        args.iter()
            .map(|arg| arg.parse::<usize>().expect("entry count"))
            .collect()
    };

    let queries: &[(&str, &str)] = &[
        ("exact title", "Git release workflow"),
        ("title prefix", "git release"),
        ("title substring", "release work"),
        ("common token", "git"),
        ("multi-word", "git release workflow"),
        ("very common", "note"),
        ("punctuation literal", "--force-with-lease"),
        ("punctuation path", "origin/main"),
        ("version", "v1.2.0"),
        ("filename", "docker-compose.yml"),
        ("case-insensitive", "GIT RELEASE"),
        ("no match", "zzzznonexistent"),
        ("empty", ""),
        ("punctuation only", ":::"),
        ("tag only", "tag:work"),
        ("tag + text", "tag:work git"),
        ("single char", "a"),
        ("multi-word common", "meeting notes"),
    ];

    for entries in sizes {
        let setup_start = Instant::now();
        let store = build_store(entries);
        let setup_ms = setup_start.elapsed().as_secs_f64() * 1000.0;
        println!("\n=== entries: {entries} (setup {setup_ms:.0} ms) ===");
        println!(
            "{:<22} {:>9} {:>9} {:>9} {:>8}  top result",
            "query", "p50 ms", "p95 ms", "mean ms", "hits"
        );

        let mut all_samples: Vec<f64> = Vec::new();
        for (label, query) in queries {
            for _ in 0..WARMUP {
                let _ = store.search(query, 60).expect("warmup search");
            }
            let mut samples = Vec::with_capacity(ITERATIONS);
            let mut hits = 0usize;
            let mut top = String::new();
            for _ in 0..ITERATIONS {
                let start = Instant::now();
                let results = store.search(query, 60).expect("search");
                let elapsed = start.elapsed().as_secs_f64() * 1000.0;
                samples.push(elapsed);
                hits = results.len();
                if top.is_empty() {
                    top = results
                        .first()
                        .map(|hit| {
                            let snippet: String = hit.snippet.chars().take(44).collect();
                            format!("{:?} [{:?}] — {}", hit.entry.title, hit.tier, snippet)
                        })
                        .unwrap_or_else(|| "-".to_string());
                }
            }
            let mut sorted = samples.clone();
            sorted.sort_by(|a, b| a.total_cmp(b));
            let p50 = percentile(&sorted, 0.50);
            let p95 = percentile(&sorted, 0.95);
            let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
            all_samples.extend(samples);
            println!(
                "{:<22} {:>9.3} {:>9.3} {:>9.3} {:>8}  {}",
                label, p50, p95, mean, hits, top
            );
        }
        all_samples.sort_by(|a, b| a.total_cmp(b));
        println!(
            "{:<22} {:>9.3} {:>9.3} {:>9.3}",
            "ALL QUERIES",
            percentile(&all_samples, 0.50),
            percentile(&all_samples, 0.95),
            all_samples.iter().sum::<f64>() / all_samples.len() as f64
        );
    }
}
