// SPDX-License-Identifier: BSD-2-Clause
//! Resolve the name references of a configuration.
//!
//! goflowd chains four kinds of objects by name:
//! observation point -> selection process -> cache -> exporting process.
//! [`pipelines`] follows the names and returns references to the objects, so
//! that a program does not have to look names up again.

use std::collections::HashMap;
use std::fmt;

use crate::generated::{
    Ipfix, IpfixCache, IpfixExportingProcess, IpfixObservationPoint, IpfixSelectionProcess,
};

/// One selection process of an observation point with what follows it.
#[derive(Debug)]
pub struct SelectionPath<'a> {
    pub selection_process: &'a IpfixSelectionProcess,
    pub cache: &'a IpfixCache,
    pub exporting_processes: Vec<&'a IpfixExportingProcess>,
}

/// An observation point and every path from it to an exporting process.
#[derive(Debug)]
pub struct ObservationPipeline<'a> {
    pub observation_point: &'a IpfixObservationPoint,
    pub selections: Vec<SelectionPath<'a>>,
}

/// A name reference that cannot be resolved.
#[derive(Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// An object has no name.
    MissingName { kind: &'static str },
    /// Two objects of one kind have the same name.
    Duplicate { kind: &'static str, name: String },
    /// A reference points to a name that does not exist.
    Unknown {
        kind: &'static str,
        name: String,
        from: String,
    },
    /// A selection process has no cache to send its output to.
    NoCache { selection_process: String },
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ResolveError::MissingName { kind } => write!(f, "a {kind} has no name"),
            ResolveError::Duplicate { kind, name } => {
                write!(f, "the {kind} name {name:?} is used twice")
            }
            ResolveError::Unknown { kind, name, from } => {
                write!(f, "{from} refers to the unknown {kind} {name:?}")
            }
            ResolveError::NoCache { selection_process } => {
                write!(
                    f,
                    "the selection process {selection_process:?} has no cache"
                )
            }
        }
    }
}

impl std::error::Error for ResolveError {}

fn index<'a, T>(
    items: &'a [T],
    kind: &'static str,
    name_of: impl Fn(&T) -> Option<&String>,
) -> Result<HashMap<&'a str, &'a T>, ResolveError> {
    let mut map = HashMap::new();
    for item in items {
        let name = name_of(item).ok_or(ResolveError::MissingName { kind })?;
        if map.insert(name.as_str(), item).is_some() {
            return Err(ResolveError::Duplicate {
                kind,
                name: name.clone(),
            });
        }
    }
    Ok(map)
}

fn lookup<'a, T>(
    map: &HashMap<&'a str, &'a T>,
    kind: &'static str,
    name: &str,
    from: &str,
) -> Result<&'a T, ResolveError> {
    map.get(name).copied().ok_or_else(|| ResolveError::Unknown {
        kind,
        name: name.to_string(),
        from: from.to_string(),
    })
}

/// Follow the name references of `config`.
///
/// `Validate::validate` already reports dangling references; this function
/// returns an error for them as well, so it is safe to call without it.
pub fn pipelines(config: &Ipfix) -> Result<Vec<ObservationPipeline<'_>>, ResolveError> {
    let selection = index(&config.selection_process, "selection process", |s| {
        s.name.as_ref()
    })?;
    let caches = index(&config.cache, "cache", |c| c.name.as_ref())?;
    let exporters = index(&config.exporting_process, "exporting process", |e| {
        e.name.as_ref()
    })?;

    let mut out = Vec::new();
    for op in &config.observation_point {
        let op_name = op.name.as_deref().ok_or(ResolveError::MissingName {
            kind: "observation point",
        })?;
        let from = format!("the observation point {op_name:?}");
        let mut selections = Vec::new();
        for sp_name in &op.selection_process {
            let sp = lookup(&selection, "selection process", sp_name, &from)?;
            let from = format!("the selection process {sp_name:?}");
            let cache_name = sp.cache.as_deref().ok_or_else(|| ResolveError::NoCache {
                selection_process: sp_name.clone(),
            })?;
            let cache = lookup(&caches, "cache", cache_name, &from)?;
            let from = format!("the cache {cache_name:?}");
            let exporting_processes = cache
                .exporting_process
                .iter()
                .map(|name| lookup(&exporters, "exporting process", name, &from))
                .collect::<Result<Vec<_>, _>>()?;
            selections.push(SelectionPath {
                selection_process: sp,
                cache,
                exporting_processes,
            });
        }
        out.push(ObservationPipeline {
            observation_point: op,
            selections,
        });
    }
    Ok(out)
}
