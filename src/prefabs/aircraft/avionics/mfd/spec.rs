/*
    Which screens a plane has and what each can show: `assets/planes/<plane>/mfd.ron`, one per plane. Roughly:

        (
          screens: [
            (name: "left", node: "mfd-l", material: Some("Screen"), pages: ["fcr", "blank"], page_action: Some("mfd_left_page")),
          ],
        )

    A screen is a mesh in the plane's model: the object `node`, and of it the part drawn with the glTF material
    `material` (an MFD object is its bezel, its buttons and its glass - only the glass shows the picture). Leave
    `material` out when the whole object is the screen. `pages` are the page kinds it cycles through (see pages.rs),
    the first shown at the start; `page_action` the input action that steps to the next. `selectable: false` keeps
    the DMS off it (a display of its own, like the RWR's); a screen with one page has no page labels on it.
*/

use std::path::Path;

use serde::Deserialize;

use super::pages;

fn default_brightness() -> f32 {
    1.0
}

fn yes() -> bool {
    true
}

/// One screen in the cockpit.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenSpec {
    /// What it's called (in messages).
    pub name: String,
    /// The model's object it's on.
    pub node: String,
    /// The glTF material of the part of `node` that's the glass - none: the whole object.
    #[serde(default)]
    pub material: Option<String>,
    /// How bright its picture shines (1 as drawn).
    #[serde(default = "default_brightness")]
    pub brightness: f32,
    /// The picture mirrored across (x) or upside down (y), for a mesh whose texture coordinates are laid out
    /// that way.
    #[serde(default)]
    pub flip: (bool, bool),
    /// The page kinds it steps through, in order (see pages.rs); the first at the start.
    pub pages: Vec<String>,
    /// The input action that steps it to its next page - none: it stays on its first.
    #[serde(default)]
    pub page_action: Option<String>,
    /// The DMS can pick it to work (an MFD) - no: a display of its own it never steps through (the RWR).
    #[serde(default = "yes")]
    pub selectable: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MfdSpec {
    pub screens: Vec<ScreenSpec>,
}

impl MfdSpec {
    pub fn parse(text: &str) -> Result<MfdSpec, String> {
        let spec: MfdSpec = ron::from_str(text).map_err(|error| error.to_string())?;
        let problems = spec.check();
        if problems.is_empty() { Ok(spec) } else { Err(problems.join("\n")) }
    }

    /// `assets/planes/<plane>/mfd.ron` - Ok(None) when the plane has none (no screens).
    pub fn load(plane: &str) -> Result<Option<MfdSpec>, String> {
        let path = Path::new("assets/planes").join(plane).join("mfd.ron");
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        MfdSpec::parse(&text).map(Some).map_err(|error| format!("{}:\n{error}", path.display()))
    }

    /// What's wrong with it: unknown page kinds, a screen without pages, two screens of a name.
    pub fn check(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for (index, screen) in self.screens.iter().enumerate() {
            if self.screens[..index].iter().any(|other| other.name == screen.name) {
                problems.push(format!("two screens are called \"{}\"", screen.name));
            }
            if screen.pages.is_empty() {
                problems.push(format!("screen \"{}\" has no pages", screen.name));
            }
            for page in &screen.pages {
                if pages::page(page).is_none() {
                    problems.push(format!("screen \"{}\": no page \"{page}\" (there are: {})", screen.name, pages::KINDS.join(", ")));
                }
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_f16s_mfd_ron_loads() {
        let spec = MfdSpec::load("f16").unwrap().expect("the F-16 has screens");
        // The two MFDs (their glass), and the RWR's scope, which the DMS never works
        assert_eq!(spec.screens.len(), 3);
        assert!(spec.screens[..2].iter().all(|screen| screen.material.as_deref() == Some("Screen") && screen.selectable));
        assert_eq!((spec.screens[2].node.as_str(), spec.screens[2].selectable), ("rwr", false));
    }

    #[test]
    fn an_unknown_page_or_a_screen_without_any_is_refused() {
        let bad = "(screens: [(name: \"l\", node: \"n\", pages: [\"teletext\"]), (name: \"r\", node: \"m\", pages: [])])";
        let problems = MfdSpec::parse(bad).unwrap_err();
        assert!(problems.contains("teletext") && problems.contains("no pages"), "{problems}");
    }
}
