use accesskit::{Action, Node, NodeId, Rect, Role, TreeId, TreeInfo, TreeUpdate};

use super::IosTreeState;
use crate::a11y::ios::{
    IosNotification, SHOW_MENU, UI_ACCESSIBILITY_SCROLL_DIRECTION_DOWN, UI_ACCESSIBILITY_SCROLL_DIRECTION_UP,
};

fn rect_node(role: Role, label: Option<&str>, children: Vec<NodeId>, click: bool) -> Node {
    let mut n = Node::new(role);
    n.set_bounds(Rect::new(0.0, 0.0, 100.0, 24.0));
    if let Some(l) = label {
        n.set_label(l);
    }
    if !children.is_empty() {
        n.set_children(children);
    }
    if click {
        n.add_action(Action::Click);
    }
    n
}

#[test]
fn deep_subtree_memoizes_interactive_descendants_linearly_and_preserves_leaves() {
    const DEPTH: u64 = 400;
    const BASE: u64 = 100; // Stay well clear of reserved ANNOUNCER (NodeId(3)).
    let root = NodeId(BASE);
    let top_id = NodeId(BASE + 1);

    // 1. Deep chain under an actionable ListItem above static leaf text: none has an interactive
    //    descendant, so the outermost actionable ListItem folds its whole subtree into one leaf.
    let mut nodes = Vec::with_capacity(DEPTH as usize + 2);
    let leaf_id = NodeId(BASE + DEPTH + 1);
    nodes.push((leaf_id, rect_node(Role::Label, Some("Leaf caption"), vec![], false)));
    for d in (BASE + 1..=BASE + DEPTH).rev() {
        let child = if d == BASE + DEPTH { leaf_id } else { NodeId(d + 1) };
        let (role, label, click) = if d == BASE + 1 {
            (Role::ListItem, Some("Row"), true)
        } else {
            (Role::GenericContainer, None, false)
        };
        nodes.push((NodeId(d), rect_node(role, label, vec![child], click)));
    }
    nodes.push((root, rect_node(Role::Window, None, vec![top_id], false)));

    let mut state = IosTreeState::default();
    let _ = state.apply_update(&TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(root)),
        tree_id: TreeId::ROOT,
        focus: root,
    });
    assert_eq!(state.elements().len(), 1);
    assert_eq!(state.elements()[0].node_id, top_id);

    // Verify `has_interactive_descendant_cached` memoizes every visited node as `Some(false)`.
    let mut cache = rustc_hash::FxHashMap::default();
    let top = state.nodes.get(&top_id.0).unwrap();
    assert!(!state.has_interactive_descendant_cached(top_id.0, top, &mut cache));
    assert_eq!(cache.len(), DEPTH as usize + 1);
    assert!(cache.values().all(|v| *v == Some(false)));

    // 2. Replace the deepest leaf with an interactive Button: every ancestor ListItem now sees
    //    `Some(true)` in O(N) total and yields the deep Button as the interactive element.
    let mut nodes2 = Vec::with_capacity(DEPTH as usize + 2);
    nodes2.push((leaf_id, rect_node(Role::Button, Some("Deep action"), vec![], true)));
    for d in (BASE + 1..=BASE + DEPTH).rev() {
        let child = if d == BASE + DEPTH { leaf_id } else { NodeId(d + 1) };
        nodes2.push((NodeId(d), rect_node(Role::ListItem, None, vec![child], true)));
    }
    nodes2.push((root, rect_node(Role::Window, None, vec![top_id], false)));

    let _ = state.apply_update(&TreeUpdate {
        nodes: nodes2,
        tree: Some(TreeInfo::new(root)),
        tree_id: TreeId::ROOT,
        focus: root,
    });
    assert_eq!(state.elements().len(), 1);
    assert_eq!(state.elements()[0].node_id, leaf_id);
}

#[test]
fn cyclic_tree_updates_terminate_without_poisoning_interactive_descendant_cache() {
    let root = NodeId(100);
    let a = NodeId(101);
    let b = NodeId(102);

    // Case 1: Non-interactive cycle A <-> B terminates cleanly without stack overflow.
    let mut state = IosTreeState::default();
    let _ = state.apply_update(&TreeUpdate {
        nodes: vec![
            (root, rect_node(Role::Window, None, vec![a], false)),
            (a, rect_node(Role::Heading, Some("Header A"), vec![b], false)),
            (b, rect_node(Role::GenericContainer, None, vec![a], false)),
        ],
        tree: Some(TreeInfo::new(root)),
        tree_id: TreeId::ROOT,
        focus: root,
    });
    assert_eq!(state.elements().len(), 1);
    assert_eq!(state.elements()[0].node_id, a);

    // Case 2: Cycle A (Button) -> B (Heading) -> A (Button): neither A nor B may get a poisoned
    // `Some(false)` entry when B queries `has_interactive_descendant_cached`.
    let mut state2 = IosTreeState::default();
    let _ = state2.apply_update(&TreeUpdate {
        nodes: vec![
            (root, rect_node(Role::Window, None, vec![a, b], false)),
            (a, rect_node(Role::Button, Some("Btn A"), vec![b], true)),
            (b, rect_node(Role::Heading, Some("Heading B"), vec![a], false)),
        ],
        tree: Some(TreeInfo::new(root)),
        tree_id: TreeId::ROOT,
        focus: root,
    });
    let mut cache = rustc_hash::FxHashMap::default();
    let node_b = state2.nodes.get(&b.0).unwrap();
    assert!(state2.has_interactive_descendant_cached(b.0, node_b, &mut cache));
}

#[test]
fn a_zoomed_views_elements_are_framed_in_the_views_points() {
    let (root, button) = (NodeId(100), NodeId(101));
    let mut window = rect_node(Role::Window, None, vec![button], false);
    window.set_transform(accesskit::Affine::scale(6.0));
    let update = || TreeUpdate {
        nodes: vec![(root, window.clone()), (button, rect_node(Role::Button, Some("Go"), vec![], true))],
        tree: Some(TreeInfo::new(root)),
        tree_id: TreeId::ROOT,
        focus: root,
    };
    let mut state = IosTreeState::default();
    let _ = state.apply_update(&update());
    let f = state.element_by_node(button).unwrap().frame;
    assert_eq!((f.width, f.height), (100.0, 24.0), "unzoomed, the tree's points are the view's");
    state.set_zoom(2.0);
    let _ = state.apply_update(&update());
    let f = state.element_by_node(button).unwrap().frame;
    assert_eq!((f.x, f.y, f.width, f.height), (0.0, 0.0, 200.0, 48.0));
}

const ROOT: NodeId = NodeId(200);
const LIST: NodeId = NodeId(201);
const ROW: NodeId = NodeId(202);

fn list_at(offset: f64) -> Node {
    let mut list = Node::new(Role::ScrollView);
    list.set_bounds(Rect::new(0.0, 0.0, 300.0, 400.0));
    list.set_scroll_y(offset);
    list.set_scroll_y_max(1000.0);
    list.add_action(Action::ScrollUp);
    list.add_action(Action::ScrollDown);
    list.set_children(vec![ROW]);
    list
}

fn update(nodes: Vec<(NodeId, Node)>, full: bool) -> TreeUpdate {
    TreeUpdate { nodes, tree: full.then(|| TreeInfo::new(ROOT)), tree_id: TreeId::ROOT, focus: ROOT }
}

fn list_tree(row: Node) -> IosTreeState {
    let mut tree = IosTreeState::default();
    tree.apply_update(&update(
        vec![
            (ROOT, rect_node(Role::Window, None, vec![LIST], false)),
            (LIST, list_at(0.0)),
            (ROW, row),
        ],
        true,
    ));
    tree
}

#[test]
fn a_three_finger_scroll_says_the_page_it_lands_on_and_is_refused_at_the_end() {
    let mut tree = list_tree(rect_node(Role::Button, Some("Row"), vec![], true));
    let down = UI_ACCESSIBILITY_SCROLL_DIRECTION_UP;
    assert!(tree.scroll_request(Some(ROW), UI_ACCESSIBILITY_SCROLL_DIRECTION_DOWN).is_none(), "nothing above the top");

    assert_eq!(tree.scroll_request(Some(ROW), down).map(|r| r.action), Some(Action::ScrollDown));
    let unrelated = tree.apply_update(&update(vec![(ROW, rect_node(Role::Button, Some("Row 1"), vec![], true))], false));
    assert!(!unrelated.notifications.iter().any(|n| matches!(n, IosNotification::PageScrolled(_))));
    let landed = tree.apply_update(&update(vec![(LIST, list_at(360.0))], false));
    assert_eq!(landed.notifications, [IosNotification::PageScrolled("Page 2 of 4".to_owned())]);

    tree.apply_update(&update(vec![(LIST, list_at(1000.0))], false));
    assert!(tree.scroll_request(Some(ROW), down).is_none(), "nothing below the bottom");
    assert!(tree.scroll_request(Some(ROW), UI_ACCESSIBILITY_SCROLL_DIRECTION_DOWN).is_some());
    let back = tree.apply_update(&update(vec![(LIST, list_at(640.0))], false));
    assert_eq!(back.notifications, [IosNotification::PageScrolled("Page 3 of 4".to_owned())]);
}

#[test]
fn a_control_with_a_context_menu_offers_show_menu_as_a_custom_action() {
    let mut row = rect_node(Role::Button, Some("Row"), vec![], true);
    row.add_action(Action::ShowContextMenu);
    let tree = list_tree(row.clone());
    let element = tree.element_by_node(ROW).expect("row element");
    assert_eq!(element.custom_actions.iter().map(|a| (a.id, a.name.as_str())).collect::<Vec<_>>(), [(SHOW_MENU, "Show menu")]);
    assert_eq!(tree.custom_action_request(ROW, SHOW_MENU).map(|r| r.action), Some(Action::ShowContextMenu));

    row.set_disabled();
    let disabled = list_tree(row);
    assert!(disabled.element_by_node(ROW).expect("row element").custom_actions.is_empty());
    assert!(disabled.custom_action_request(ROW, SHOW_MENU).is_none());

    let plain = list_tree(rect_node(Role::Button, Some("Row"), vec![], true));
    assert!(plain.custom_action_request(ROW, SHOW_MENU).is_none());
}
