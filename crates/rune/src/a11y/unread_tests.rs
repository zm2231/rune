use accesskit::{NodeId, Role, TreeUpdate};

use crate::{Cx, Direction, El, Env, Runtime, col, text};

const SAID: &str = "I've told @collab to run \u{202f}\u{202f}npm\u{202f}\u{202f} now";
const READ: &str = "I've told @collab to run npm now";

fn marked(key: &'static str) -> El {
    text(SAID).key(key).isolate(0..4, Direction::Ltr).isolate(10..17, Direction::Ltr).isolate(25..40, Direction::Ltr).uncopied(25..31).uncopied(34..40)
}

fn words(_: &(), _: &mut Cx<()>) -> El {
    col().w(600.0).child(marked("plain")).child(marked("picked").selectable(true))
}

fn tree() -> (Runtime<()>, TreeUpdate) {
    let mut rt = Runtime::new((), words, (700.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let tree = rt.accessibility_tree();
    (rt, tree)
}

fn keyed<'a>(tree: &'a TreeUpdate, key: &str) -> (NodeId, &'a accesskit::Node) {
    tree.nodes.iter().find(|(_, n)| n.author_id() == Some(key)).map(|(i, n)| (*i, n)).unwrap()
}

fn runs<'a>(tree: &'a TreeUpdate, of: &accesskit::Node) -> Vec<(NodeId, &'a accesskit::Node)> {
    of.children().iter().filter_map(|id| tree.nodes.iter().find(|(i, n)| i == id && n.role() == Role::TextRun)).map(|(i, n)| (*i, n)).collect()
}

#[test]
fn a_reader_gets_text_without_its_isolate_marks_or_code_padding() {
    let (_, tree) = tree();
    let (_, plain) = keyed(&tree, "plain");
    assert_eq!(plain.value().or(plain.label()), Some(READ), "a label reads as copying takes it");
    let (_, picked) = keyed(&tree, "picked");
    let runs = runs(&tree, picked);
    assert!(!runs.is_empty(), "selectable text has runs");
    assert_eq!(runs.iter().map(|(_, r)| r.value().unwrap_or_default()).collect::<String>(), READ, "its runs read without the marks");
    for (_, r) in &runs {
        let lengths = r.character_lengths();
        assert_eq!(lengths.iter().map(|&l| usize::from(l)).sum::<usize>(), r.value().unwrap_or_default().len(), "a run's lengths cover its value");
        assert!(lengths.iter().all(|&l| l > 0));
        assert_eq!(lengths.len(), r.character_positions().unwrap_or_default().len());
        assert_eq!(lengths.len(), r.character_widths().unwrap_or_default().len());
    }
}

#[test]
fn a_character_a_reader_was_shown_is_the_same_drawn_character_for_selection() {
    let (rt, tree) = tree();
    let (_, picked) = keyed(&tree, "picked");
    let (_, run) = runs(&tree, picked)[0];
    let shown = run.value().unwrap_or_default();
    let i = rt.tree.nodes.iter().position(|n| n.key.as_deref() == Some("picked")).unwrap();
    let (content, lines) = rt.core().a11y_lines(i).unwrap();
    for word in ["I've", "@collab", "npm", "now"] {
        let at = shown.find(word).unwrap();
        let mut sum = 0;
        let c = run.character_lengths().iter().position(|&l| {
            sum += usize::from(l);
            sum > at
        }).unwrap();
        let byte = super::text::byte_at(&lines, 0, c).unwrap();
        let drawn = content[byte..].trim_start_matches(['\u{2066}', '\u{2069}', '\u{202f}']);
        assert!(drawn.starts_with(word), "{word}: character {c} is drawn byte {byte}, {:?}", &content[byte..]);
    }
}
