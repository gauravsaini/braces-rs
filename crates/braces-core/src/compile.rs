//! Faithful port of micromatch/braces `lib/compile.js`.
//! (The reference's stray `console.log('node.isClose', ...)` at
//! lib/compile.js:17 is a side effect, deliberately not replicated —
//! FINDINGS.md §2.17.)

use crate::ast::{Ast, NodeId, NodeType};
use crate::error::BracesError;
use crate::fill::{fill, FillOptions, FillOut};
use crate::options::Options;
use crate::utils::{is_invalid_brace, reduce};

/// CVE-2026-93687 (G10): iterative walk over an explicit heap stack —
/// zero recursion, so compiling an AST of any depth can never overflow
/// the native stack. The walk has no post-order work (every branch either
/// emits and returns, or falls through to its children in order), so a
/// plain `(node, parent)` work stack with children pushed in reverse
/// order visits nodes in exactly the recursive order. `compile()` still
/// enforces `MAX_AST_DEPTH` via `check_depth` first, so ASTs deeper
/// than 10,000 surface the typed `RangeError` instead of compiling.
fn walk(
    ast: &mut Ast,
    root: NodeId,
    opts: &Options,
    out: &mut Vec<u16>,
) -> Result<(), BracesError> {
    let mut stack: Vec<(NodeId, Option<NodeId>)> = vec![(root, None)];
    while let Some((node, parent)) = stack.pop() {
        let invalid_block = match parent {
            Some(p) => is_invalid_brace(ast, p),
            None => false,
        };
        let n_invalid = ast.node(node).invalid;
        let escape = opts.escape_invalid;
        let invalid_node = n_invalid == Some(true) && escape;
        let invalid = invalid_block || invalid_node;
        let prefix: &[u16] = if escape { &[b'\\' as u16] } else { &[] };

        let ty = ast.node(node).ty;
        let is_open = ast.node(node).is_open;
        let is_close = ast.node(node).is_close;
        let value = ast.node(node).value.clone();

        if is_open {
            out.extend_from_slice(prefix);
            out.extend_from_slice(value.as_deref().unwrap_or(&[]));
            continue;
        }
        if is_close {
            out.extend_from_slice(prefix);
            out.extend_from_slice(value.as_deref().unwrap_or(&[]));
            continue;
        }
        if ty == NodeType::Open {
            if invalid {
                out.extend_from_slice(prefix);
                out.extend_from_slice(value.as_deref().unwrap_or(&[]));
            } else {
                out.push(b'(' as u16);
            }
            continue;
        }
        if ty == NodeType::Close {
            if invalid {
                out.extend_from_slice(prefix);
                out.extend_from_slice(value.as_deref().unwrap_or(&[]));
            } else {
                out.push(b')' as u16);
            }
            continue;
        }
        if ty == NodeType::Comma {
            let prev_ty = ast.node(node).prev.map(|p| ast.node(p).ty);
            if prev_ty == Some(NodeType::Comma) {
                continue;
            }
            if invalid {
                out.extend_from_slice(value.as_deref().unwrap_or(&[]));
            } else {
                out.push(b'|' as u16);
            }
            continue;
        }
        if let Some(v) = &value {
            if !v.is_empty() {
                out.extend_from_slice(v);
                continue;
            }
        }
        let ranges = ast.node(node).ranges;
        let has_nodes = ast.node(node).has_nodes();
        if has_nodes && ranges > 0 {
            let args = reduce(ast, node);
            // Displaced options (see expand.rs): a fractional pattern
            // step puts the 4th reduce element in fill's options slot,
            // so `toRegex` is dropped and fill returns a List, not a
            // Regex — the reference then applies its `compile.js:44`
            // rule to the array (`args.length > 1 && range.length > 1`
            // → `(comma-joined)`, else the bare joined range).
            let fopts = if args.len() >= 4 {
                FillOptions::default()
            } else {
                FillOptions::from_compile_options(opts)
            };
            let filled = fill(
                args.first().map(|v| v.as_slice()).unwrap_or(&[]),
                args.get(1).map(|v| v.as_slice()),
                args.get(2).map(|v| v.as_slice()),
                &fopts,
            )?;
            if let FillOut::Regex(range) = filled {
                if !range.is_empty() {
                    if args.len() > 1 && range.len() > 1 {
                        out.push(b'(' as u16);
                        out.extend_from_slice(&range);
                        out.push(b')' as u16);
                    } else {
                        out.extend_from_slice(&range);
                    }
                    continue;
                }
            } else if let FillOut::List(items) = filled {
                if !items.is_empty() {
                    // Comma-join, exactly as the reference's template
                    // literal coerces the array (`[1,2,3]` → `"1,2,3"`).
                    let mut joined: Vec<u16> = Vec::new();
                    for (i, it) in items.iter().enumerate() {
                        if i > 0 {
                            joined.push(b',' as u16);
                        }
                        joined.extend_from_slice(it);
                    }
                    if args.len() > 1 && items.len() > 1 {
                        out.push(b'(' as u16);
                        out.extend_from_slice(&joined);
                        out.push(b')' as u16);
                    } else {
                        out.extend_from_slice(&joined);
                    }
                    continue;
                }
            }
        }
        if has_nodes {
            let children = ast.node(node).children.clone();
            for child in children.into_iter().rev() {
                stack.push((child, Some(node)));
            }
        }
    }
    Ok(())
}

/// Compile an AST into a regex-source string.
pub fn compile(ast: &mut Ast, opts: &Options) -> Result<Vec<u16>, BracesError> {
    crate::ast::check_depth(&ast.nodes, ast.root)?;
    let root = ast.root;
    let mut out = Vec::with_capacity(ast.input.len() * 2);
    walk(ast, root, opts, &mut out)?;
    Ok(out)
}
