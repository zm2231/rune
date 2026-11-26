//! The AccessKit requests UIKit's accessibility callbacks turn into: activate, adjust, custom
//! actions, focus and three-finger scrolls.

use accesskit::{Action, ActionData, ActionRequest, NodeId, ScrollUnit, TreeId};

use super::super::{SHOW_MENU, paging, scroll_direction_to_action};
use super::IosTreeState;

impl IosTreeState {
    /// Builds the AccessKit [`ActionRequest`] for UIKit's `accessibilityActivate`.
    pub(crate) fn activate_request(&self, id: NodeId) -> Option<ActionRequest> {
        let node = self.nodes.get(&id.0)?;
        if node.is_disabled() {
            return None;
        }
        let action = if node.supports_action(Action::Click) {
            Action::Click
        } else if node.supports_action(Action::Expand) {
            Action::Expand
        } else if node.supports_action(Action::Collapse) {
            Action::Collapse
        } else if node.supports_action(Action::Focus) {
            Action::Focus
        } else {
            return None;
        };
        Some(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: id,
            data: None,
        })
    }

    /// Builds the AccessKit [`ActionRequest`] for UIKit's `accessibilityIncrement`.
    pub(crate) fn increment_request(&self, id: NodeId) -> Option<ActionRequest> {
        let node = self.nodes.get(&id.0)?;
        if node.is_disabled() || !node.supports_action(Action::Increment) {
            return None;
        }
        Some(ActionRequest {
            action: Action::Increment,
            target_tree: TreeId::ROOT,
            target_node: id,
            data: None,
        })
    }

    /// Builds the AccessKit [`ActionRequest`] for UIKit's `accessibilityDecrement`.
    pub(crate) fn decrement_request(&self, id: NodeId) -> Option<ActionRequest> {
        let node = self.nodes.get(&id.0)?;
        if node.is_disabled() || !node.supports_action(Action::Decrement) {
            return None;
        }
        Some(ActionRequest {
            action: Action::Decrement,
            target_tree: TreeId::ROOT,
            target_node: id,
            data: None,
        })
    }

    /// Builds the AccessKit [`ActionRequest`] for one `UIAccessibilityCustomAction`.
    pub(crate) fn custom_action_request(&self, id: NodeId, action_id: i32) -> Option<ActionRequest> {
        let node = self.nodes.get(&id.0)?;
        if node.is_disabled() {
            return None;
        }
        let own = node.supports_action(Action::CustomAction) && node.custom_actions().iter().any(|a| a.id == action_id);
        if !own && action_id == SHOW_MENU && node.supports_action(Action::ShowContextMenu) {
            return Some(ActionRequest {
                action: Action::ShowContextMenu,
                target_tree: TreeId::ROOT,
                target_node: id,
                data: None,
            });
        }
        if !own {
            return None;
        }
        Some(ActionRequest {
            action: Action::CustomAction,
            target_tree: TreeId::ROOT,
            target_node: id,
            data: Some(ActionData::CustomAction(action_id)),
        })
    }

    /// Builds AccessKit requests for UIKit's `accessibilityElementDidBecomeFocused`.
    pub(crate) fn focus_requests(&self, id: NodeId) -> Vec<ActionRequest> {
        let Some(node) = self.nodes.get(&id.0) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if node.supports_action(Action::ScrollIntoView) {
            out.push(ActionRequest {
                action: Action::ScrollIntoView,
                target_tree: TreeId::ROOT,
                target_node: id,
                data: None,
            });
        }
        if node.supports_action(Action::Focus) {
            out.push(ActionRequest {
                action: Action::Focus,
                target_tree: TreeId::ROOT,
                target_node: id,
                data: None,
            });
        }
        out
    }

    /// Builds the AccessKit page-scroll [`ActionRequest`] for UIKit's `accessibilityScroll:`, or
    /// `None` when the scroll view has nothing left that way, so VoiceOver plays its boundary
    /// sound. A sent scroll's page is announced by the update that moves it.
    pub(crate) fn scroll_request(
        &mut self,
        target: Option<NodeId>,
        raw_direction: isize,
    ) -> Option<ActionRequest> {
        let (scroll_id, (can_y, can_x)) = target
            .and_then(|id| self.element_by_node(id))
            .and_then(|el| el.scroll_container.map(|sid| (sid, el.scroll_axes)))
            .or_else(|| {
                self.focus
                    .and_then(|id| self.element_by_node(id))
                    .and_then(|el| el.scroll_container.map(|sid| (sid, el.scroll_axes)))
            })
            .or(self.default_scroll)?;

        let action = scroll_direction_to_action(raw_direction, can_y, can_x)?;
        let scroll_node = self.nodes.get(&scroll_id.0)?;
        if scroll_node.is_disabled() || !scroll_node.supports_action(action) || !paging::ahead(scroll_node, action) {
            return None;
        }
        self.paging = Some((scroll_id, paging::vertical(action)));
        Some(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: scroll_id,
            data: Some(ActionData::ScrollUnit(ScrollUnit::Page)),
        })
    }
}
