//! `lower-live-held`: more `live` resources at once than a native app has one server hold. The
//! engine asks for the rest about once a second (LLP 1016.004 D8).
//!
//! Named are only resources of the root that are asked together: each one's `when` is a part of
//! the longest `when` among them, and one server answers them all.

use super::launch::authored;
use crate::LowerError;
use contract_syntax::{same::same, BinOp, Expr, SourceDecl, SourceWord};
use contract_types::Checked;

/// `HOLDS` of `engine/core-data/src/feeds.rs`.
const HOLDS: usize = 2;

pub(super) fn check(checked: &Checked<'_>, out: &mut Vec<LowerError>) {
    let mut live = Vec::new();
    for r in &checked.expanded.root.resources {
        // A component inside an `if` is not always there.
        let root = r.each.is_none() && !r.name.contains('#');
        let source = checked.file.sources.iter().find(|s| s.name == r.source);
        if let Some(server) = source.filter(|_| root).and_then(server) {
            live.push((r, server, parts(r.gate.as_ref())));
        }
    }
    let together = |(_, server, gate): &(_, &str, Vec<&Expr>)| {
        let part = |e: &&Expr| gate.iter().any(|g| same(g, e));
        let asked = live
            .iter()
            .filter(|(_, s, g)| s == server && g.iter().all(part));
        asked.map(|(r, ..)| *r).collect::<Vec<_>>()
    };
    let Some(most) = live.iter().map(together).max_by_key(Vec::len) else {
        return;
    };
    if most.len() > HOLDS {
        let names: Vec<_> = most.iter().map(|r| authored(&r.name)).collect();
        let (last, first) = names.split_last().unwrap();
        out.push(LowerError {
            id: "lower-live-held",
            message: format!(
                "`{}` and `{last}` are `live` at the same time. If their server holds live requests, an iOS, Android or macOS app has it hold only two of them. It asks for the others about once a second, so their changes show later. Keep `live` on the two that must be quick, or read them all from one source (docs/site/pages/contract.md, \"Hold a live request\")",
                first.join("`, `")
            ),
            span: most[HOLDS].span,
        });
    }
}

/// The server of a `live` source, if the source names it without a parameter.
fn server(source: &SourceDecl) -> Option<&str> {
    let line = |key| source.lines.iter().find(|line| line.key == key);
    line("live")?;
    // A shorter limit would end a held request.
    if matches!(line("timeout").map(|l| l.timeout_ms(true)), Some(Ok(Some(ms))) if ms < 10_000) {
        return None;
    }
    match line("url")?.words.first()? {
        SourceWord::ApiBase(setting) => Some(setting),
        SourceWord::Quoted(url) => {
            let server = url.split('/').nth(2)?;
            (!server.contains('{')).then_some(server)
        }
        _ => None,
    }
}

/// The conditions that `gate` joins with `&&`.
fn parts(gate: Option<&Expr>) -> Vec<&Expr> {
    match gate {
        Some(Expr::Binary(BinOp::And, a, b, _)) => [parts(Some(a)), parts(Some(b))].concat(),
        gate => gate.into_iter().collect(),
    }
}
