//! Port of micromatch/braces `lib/stringify.js`.
//!
//! Reconstructs the raw pattern text from an AST (or subtree). Note the
//! reference's inner walker always re-defaults `parent` to `{}`, so
//! `invalidBlock` is constantly false — only `invalidNode` (node.invalid &&
//! escapeInvalid on open/close leaves) matters.
//!
//! CVE-2026-93687 (G10): the walker is iterative — an explicit heap stack,
//! zero recursion — so stringifying an AST of any depth can never overflow
//! the native stack. The public `api::stringify_ast` path additionally
//! enforces `MAX_AST_DEPTH` via `check_depth` before calling
//! `stringify_ast` here; `stringify_subtree` (used by the parser's comma
//! surgery and expand's invalid/dollar fallback) is likewise iterative,
//! which is what makes `parse.rs:257` stack-safe.

use crate::ast::{Node, NodeId, NodeType};

#[inline]
fn is_open_or_close(n: &Node) -> bool {
    matches!(n.ty, NodeType::Open | NodeType::Close) || n.open || n.close
}

/// Iterative pre-order walk: `stack` holds node ids in reverse visit
/// order, so children are emitted in source order. A node with a value
/// emits it (with the invalid-node escape prefix); any other node
/// contributes only its children.
fn walk(nodes: &[Node], id: NodeId, escape_invalid: bool, out: &mut Vec<u16>) {
    let mut stack: Vec<NodeId> = vec![id];
    while let Some(id) = stack.pop() {
        let n = &nodes[id];
        if n.has_value() {
            let invalid_node = n.invalid == Some(true) && escape_invalid;
            if invalid_node && is_open_or_close(n) {
                out.push(b'\\' as u16);
            }
            out.extend_from_slice(n.value.as_ref().unwrap());
            continue;
        }
        for &child in n.children.iter().rev() {
            stack.push(child);
        }
    }
}

/// Stringify a whole AST (the `braces.stringify` path).
pub fn stringify_ast(nodes: &[Node], root: NodeId, escape_invalid: bool) -> Vec<u16> {
    let mut out = Vec::new();
    walk(nodes, root, escape_invalid, &mut out);
    out
}

/// Stringify a subtree (used by the parser's comma surgery and expand's
/// invalid/dollar fallback). Port of the same inner walker.
pub fn stringify_subtree(nodes: &[Node], id: NodeId, escape_invalid: bool) -> Vec<u16> {
    let mut out = Vec::new();
    walk(nodes, id, escape_invalid, &mut out);
    out
}
