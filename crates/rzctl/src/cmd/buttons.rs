//! Mouse buttons: `button`. The button names are the entry's.

use rzproto::cap::buttons;
use rzproto::catalog::{ButtonDef, Cap};
use rzproto::{Action, Button, CapKind, Layer, Session};

use super::{was, Verb};
use crate::{outln, usage, CliError, CliResult, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "button",
    cap: Some(CapKind::Buttons),
    args: "[NAME [ACTION]] [--hypershift]",
    help: |c| match c {
        Some(Cap::Buttons {
            ids, hypershift, ..
        }) => format!(
            "button assignments{}; NAME is one of {}",
            if *hypershift {
                ", --hypershift for that layer"
            } else {
                ""
            },
            ids.iter().map(|b| b.name).collect::<Vec<_>>().join(" ")
        ),
        _ => "button assignments".into(),
    },
    run,
}];

pub fn layer_name(layer: Layer) -> &'static str {
    match layer {
        Layer::Normal => "",
        Layer::Hypershift => " (hypershift)",
    }
}

pub fn parse_action(words: &[&str]) -> CliResult<Action> {
    words.join(" ").parse().map_err(CliError::Usage)
}

fn ids(s: &Session) -> &'static [ButtonDef] {
    match s.has(CapKind::Buttons) {
        Some(Cap::Buttons { ids, .. }) => ids,
        _ => &[],
    }
}

/// A button by the entry's name, else by rzproto's name for an id the
/// entry has.
fn button_named(s: &Session, name: &str) -> Option<Button> {
    let ids = ids(s);
    let lower = name.to_ascii_lowercase();
    if let Some(b) = ids.iter().find(|b| b.name == lower) {
        return Some(Button(b.id));
    }
    Button::from_name(&lower).filter(|b| ids.iter().any(|d| d.id == b.0))
}

fn run(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let layer = if args.contains(&"--hypershift") {
        Layer::Hypershift
    } else {
        Layer::Normal
    };
    let words: Vec<&str> = args
        .iter()
        .copied()
        .filter(|w| *w != "--hypershift")
        .collect();
    match words.split_first() {
        None => {
            for b in ids(s) {
                let a = buttons::button(s, Button(b.id), layer)?;
                outln!(io, "{:<12}{a}{}", b.name, layer_name(layer));
            }
        }
        Some((name, action)) => {
            let Some(b) = button_named(s, name) else {
                return usage(format!("unknown button: {name}"));
            };
            if action.is_empty() {
                outln!(io, "{}{}", buttons::button(s, b, layer)?, layer_name(layer));
            } else {
                let action = parse_action(action)?;
                was(
                    s,
                    io,
                    |s| buttons::button(s, b, layer),
                    |a| format!("{a}{}", layer_name(layer)),
                )?;
                buttons::set_button(s, b, layer, &action)?;
            }
        }
    }
    Ok(())
}
