//! Recursive cycle detection across [`kyu_ir::Schema`] definition graphs.

use std::collections::{BTreeMap, BTreeSet};

use kyu_config::RecursiveMode;
use kyu_ir::{Schema, SchemaId, Shape};

use crate::EmitError;

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Active,
    Done,
}

/// Directed back-edges `(from_id, to_id)` that close recursive type cycles.
#[derive(Clone, Debug, Default)]
pub(crate) struct CycleSet {
    edges: BTreeSet<(SchemaId, SchemaId)>,
}

impl CycleSet {
    /// Scans `schema` for recursive type cycles and either records back-edges
    /// or fails under [`RecursiveMode::Error`].
    pub(crate) fn analyze(schema: &Schema, mode: RecursiveMode) -> Result<Self, EmitError> {
        let mut state: BTreeMap<SchemaId, VisitState> = BTreeMap::new();
        let mut edges = BTreeSet::new();

        for root in &schema.roots {
            visit(schema, root, mode, &mut state, &mut edges)?;
        }
        for id in schema.definitions.keys() {
            if !state.contains_key(id) {
                visit(schema, id, mode, &mut state, &mut edges)?;
            }
        }
        Ok(Self { edges })
    }

    /// Returns true if the directed edge from `from` to `to` closes a cycle.
    #[must_use]
    pub(crate) fn is_cyclic_edge(&self, from: &SchemaId, to: &SchemaId) -> bool {
        self.edges.contains(&(from.clone(), to.clone()))
    }
}

fn visit(
    schema: &Schema,
    id: &SchemaId,
    mode: RecursiveMode,
    state: &mut BTreeMap<SchemaId, VisitState>,
    edges: &mut BTreeSet<(SchemaId, SchemaId)>,
) -> Result<(), EmitError> {
    if state.get(id).copied() == Some(VisitState::Done) {
        return Ok(());
    }
    state.insert(id.clone(), VisitState::Active);

    if let Some(def) = schema.definition(id) {
        for child in direct_children(&def.shape) {
            match state.get(&child).copied() {
                Some(VisitState::Active) => {
                    if matches!(mode, RecursiveMode::Error) {
                        return Err(EmitError::cycle_rejected(def));
                    }
                    edges.insert((id.clone(), child));
                }
                Some(VisitState::Done) => {}
                None => visit(schema, &child, mode, state, edges)?,
            }
        }
    }

    state.insert(id.clone(), VisitState::Done);
    Ok(())
}

fn direct_children(shape: &Shape) -> Vec<SchemaId> {
    match shape {
        Shape::Struct(st) => st
            .fields
            .iter()
            .map(|f| f.schema_id.clone())
            .chain(st.patterns.iter().map(|p| p.entry_schema.clone()))
            .collect(),
        Shape::Disjunction(disj) => disj.branches.iter().map(|b| b.schema_id.clone()).collect(),
        Shape::Tuple(tuple) => tuple
            .elements
            .iter()
            .cloned()
            .chain(tuple.tail.iter().cloned())
            .collect(),
        Shape::Alias { target, newtype: _ } | Shape::Ref { target } => vec![target.clone()],
        Shape::Constrained { inner, rules: _ } => vec![inner.clone()],
        // `List` and `Map` already allocate behind `Vec`/`BTreeMap`, so they
        // break Rust type-size recursion on their own.
        Shape::List(_)
        | Shape::Map(_)
        | Shape::Primitive {
            scalar: _,
            numeric_bounds: _,
            string_rules: _,
        }
        | Shape::Literal { literal: _ }
        | Shape::Any => Vec::new(),
    }
}
