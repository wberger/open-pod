// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};
use open_pod_pbdf::Reader;

use crate::{Edition, Result};

/// A node of the track graph (`.pj`). Node `i` belongs to section `i`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphNode {
    /// Position.
    pub position: FixedVec3,
    /// Distance from the start.
    pub distance: Fixed,
    /// First record of its neighbour chain.
    pub neighbour: Option<usize>,
    /// Arcs leaving the node.
    pub outgoing: Vec<usize>,
    /// Arcs arriving at the node.
    pub incoming: Vec<usize>,
}

/// An arc of the track graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphArc {
    /// Node it leaves, whose section holds its trails.
    pub parent: usize,
    /// Node it arrives at.
    pub child: usize,
    /// Trails of that section running along the arc.
    pub trails: Vec<i32>,
    /// Index in `trails` of the trail the points come from.
    pub reference: usize,
    /// Distance from the start of each point of that trail.
    pub distances: Vec<Fixed>,
}

/// A record of a neighbour chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphNeighbour {
    /// The neighbouring node.
    pub node: usize,
    /// A node the search does not walk into from here.
    pub exclude: Option<usize>,
    /// The next record.
    pub next: Option<usize>,
}

/// The track graph of a difficulty level (`.pj`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackGraph {
    /// Lap length.
    pub length: Fixed,
    /// Nodes.
    pub nodes: Vec<GraphNode>,
    /// Arcs.
    pub arcs: Vec<GraphArc>,
    /// Neighbour records.
    pub neighbours: Vec<GraphNeighbour>,
}

/// A reference stored 1-based, with −1 or 0 for none.
fn one_based(value: i32) -> Option<usize> {
    usize::try_from(value).ok()?.checked_sub(1)
}

fn references(r: &mut Reader<'_>) -> Result<Vec<usize>> {
    let n = r.count(4)?;
    (0..n)
        .map(|_| Ok(one_based(r.i32()?).unwrap_or_default()))
        .collect()
}

impl TrackGraph {
    /// Parses the graph after its file name. OEM graphs have no neighbour records.
    pub(super) fn parse(r: &mut Reader<'_>, edition: Edition) -> Result<Self> {
        let length = r.fixed()?;
        let node_count = r.count(24)?;
        let arc_count = r.count(20)?;
        let neighbour_count = match edition {
            Edition::Oem => 0,
            Edition::Retail => {
                let count = r.count(12)?;
                let _allocation = r.i32()?;
                count
            }
        };
        let nodes = (0..node_count)
            .map(|_| {
                Ok(GraphNode {
                    position: r.vec3()?,
                    distance: r.fixed()?,
                    neighbour: match edition {
                        Edition::Oem => None,
                        Edition::Retail => usize::try_from(r.i32()?).ok(),
                    },
                    outgoing: references(r)?,
                    incoming: references(r)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let arcs = (0..arc_count)
            .map(|_| {
                let parent = one_based(r.i32()?).unwrap_or_default();
                let child = one_based(r.i32()?).unwrap_or_default();
                let n = r.count(4)?;
                let trails = (0..n).map(|_| Ok(r.i32()?)).collect::<Result<Vec<_>>>()?;
                let reference = usize::try_from(r.i32()?).unwrap_or_default();
                let n = r.count(4)?;
                let distances = (0..n).map(|_| Ok(r.fixed()?)).collect::<Result<Vec<_>>>()?;
                Ok(GraphArc {
                    parent,
                    child,
                    trails,
                    reference,
                    distances,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let neighbours = (0..neighbour_count)
            .map(|_| {
                Ok(GraphNeighbour {
                    node: one_based(r.i32()?).unwrap_or_default(),
                    exclude: one_based(r.i32()?),
                    next: usize::try_from(r.i32()?).ok(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            length,
            nodes,
            arcs,
            neighbours,
        })
    }
}
