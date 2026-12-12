// SPDX-License-Identifier: GPL-3.0-or-later
//! The computer drivers of a difficulty (`.con`).

use open_pod_pbdf::Reader;

use super::is_present;
use crate::Result;

/// One entry of a driver's attack list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attack {
    /// Handler type.
    pub kind: i32,
    /// The relation bits it answers.
    pub context: i32,
    /// Its chance, out of 100.
    pub percent: i32,
}

/// A computer driver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Competitor {
    /// Shown in the ranking.
    pub name: String,
    /// Picks its driving lines.
    pub level: i32,
    /// 1 passive, 2 defensive, 3 aggressive; not read by the AI.
    pub behaviour: i32,
    /// Its car's slot, as decimal text in the file; `None` when not a number.
    pub car: Option<i32>,
    /// What it does near other cars.
    pub attacks: Vec<Attack>,
}

/// A competitor block: the drivers, empty when the block names no file.
pub(super) fn parse(r: &mut Reader<'_>) -> Result<Vec<Competitor>> {
    let _block = r.pstring()?;
    parse_file(r)
}

/// The drivers' file after the block name: its name, then the drivers; none when absent.
pub(super) fn parse_file(r: &mut Reader<'_>) -> Result<Vec<Competitor>> {
    if !is_present(&r.pstring()?) {
        return Ok(Vec::new());
    }
    let n = r.count(20)?;
    (0..n)
        .map(|_| {
            let name = r.pstring()?;
            let level = r.i32()?;
            let behaviour = r.i32()?;
            let car = r.pstring()?.trim().parse().ok();
            let attacks = r.count(12)?;
            let attacks = (0..attacks)
                .map(|_| {
                    Ok(Attack {
                        kind: r.i32()?,
                        context: r.i32()?,
                        percent: r.i32()?,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(Competitor {
                name,
                level,
                behaviour,
                car,
                attacks,
            })
        })
        .collect()
}
