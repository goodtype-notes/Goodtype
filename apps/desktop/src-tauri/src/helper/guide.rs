//! The bundled skill as on-demand guides. In-app assistants get only the short core (Essentials
//! and the Guides index) as their system prompt and load a topic with `get_guide` when a task
//! needs it. `SKILL.md` stays the single source; the terminal skill ships it whole.

const SKILL: &str = include_str!("../../../../../crates/goodtype-mcp/skill/goodtype/SKILL.md");

/// Topic → the `## ` headings (by prefix) it returns, in order.
pub const GUIDES: &[(&str, &[&str])] = &[
    ("workflow", &["Short workflow"]),
    ("pages", &["Work across pages"]),
    ("proposals", &["Choose the proposal target"]),
    ("typst", &["Typst essentials"]),
    ("recipes", &["Function plot", "Short engineering recipes"]),
    ("packages", &["Package documentation"]),
    ("python", &["Python calculation cells"]),
    ("presets", &["Reviewed presets"]),
    ("images", &["Image forwarding and grants"]),
];
const CORE: &[&str] = &["Essentials", "Guides"];

/// `(heading, whole section including the heading line)` for every `## ` section.
fn sections() -> Vec<(&'static str, String)> {
    let skill = SKILL.strip_prefix('\u{feff}').unwrap_or(SKILL);
    let mut out = Vec::new();
    for part in skill.split("\n## ").skip(1) {
        let heading = part.lines().next().unwrap_or("").trim();
        out.push((
            heading,
            format!("## {}", part.trim_end()).replace("\r\n", "\n"),
        ));
    }
    out
}

fn section_text(prefixes: &[&str]) -> String {
    let all = sections();
    prefixes
        .iter()
        .filter_map(|prefix| all.iter().find(|(h, _)| h.starts_with(prefix)))
        .map(|(_, text)| text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The system-prompt part of the skill: Essentials and the Guides index.
pub fn core() -> String {
    section_text(CORE)
}

pub fn guide(topic: &str) -> Result<String, String> {
    GUIDES
        .iter()
        .find(|(name, _)| *name == topic)
        .map(|(_, headings)| section_text(headings))
        .ok_or_else(|| {
            format!(
                "Unknown topic. Choose one of: {}",
                GUIDES
                    .iter()
                    .map(|(n, _)| *n)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_section_is_core_or_exactly_one_guide_and_the_index_matches() {
        for (heading, _) in sections() {
            let core = CORE.iter().any(|c| heading.starts_with(c));
            let topics = GUIDES
                .iter()
                .filter(|(_, hs)| hs.iter().any(|p| heading.starts_with(p)))
                .count();
            assert_eq!(
                usize::from(core) + topics,
                1,
                "section {heading:?} needs one home"
            );
        }
        let index = section_text(&["Guides"]);
        for (topic, _) in GUIDES {
            assert!(
                index.contains(&format!("`{topic}`")),
                "Guides index lists {topic}"
            );
            assert!(guide(topic).unwrap().len() > 200, "{topic} has content");
        }
        assert!(guide("nope").unwrap_err().contains("python"));
    }

    #[test]
    fn the_core_prompt_stays_short() {
        let core = core();
        assert!(core.starts_with("## Essentials"));
        assert!(core.contains("get_guide"));
        assert!(core.lines().count() <= 30, "{} lines", core.lines().count());
        assert!(core.len() < 4000, "{} bytes", core.len());
    }
}

#[cfg(test)]
mod style_tests {
    use super::*;

    #[test]
    fn python_cells_prefer_comments_and_small_cells() {
        assert!(core().contains("minimal Markdown"));
        let python = guide("python").unwrap();
        assert!(python.contains("code comments"));
        assert!(python.contains("several small cells"));
        assert!(!python.contains("Give explanations in Markdown"));
    }

    #[test]
    fn the_skill_has_no_lost_characters() {
        // An earlier edit replaced ±, ², quotes and dashes with '?'.
        for bad in ["[?0", "m/s?", " ? ", "?Python"] {
            assert!(!SKILL.contains(bad), "{bad}");
        }
    }
}
