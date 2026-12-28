//! Checks a flow, and draws it.

use std::fmt::Write;

use crate::Routes;
use crate::app::{Core, Known};

/// What stops a flow from being built.
pub(crate) fn problems(core: &Core) -> Vec<String> {
    known(core)
        .filter_map(|(name, known)| {
            let name = short(name);

            match &known.routes {
                None if known.opens.is_empty() => {
                    Some(format!("Action `{name}` opens nothing. List its screens in `opens`."))
                }
                Some(routes) if is_dead_end(routes) => {
                    Some(format!("Screen `{name}` has no routes. Add one, or use `Routes::end()` for a last screen."))
                }
                _ => None,
            }
        })
        .collect()
}

fn is_dead_end(routes: &Routes) -> bool {
    routes.rules.is_empty() && routes.back.is_none() && !routes.ends
}

/// What a flow can run with, but probably does not mean.
pub(crate) fn warnings(core: &Core) -> Vec<String> {
    let mut warnings = Vec::new();

    for (name, known) in known(core) {
        let Some(routes) = &known.routes else {
            continue;
        };

        let screen = short(name);
        let mut seen: Vec<String> = Vec::new();
        let mut matches_anything = false;

        for rule in &routes.rules {
            let label = rule.decision.describe();
            let to = short(&rule.to.name);

            if matches_anything {
                warnings.push(format!(
                    "Screen `{screen}`: {label} to `{to}` can never match, because it comes after a rule that matches every answer."
                ));
            } else if label != "custom" && seen.contains(&label) {
                warnings.push(format!(
                    "Screen `{screen}`: {label} to `{to}` can never match, because an earlier rule has the same answer."
                ));
            }

            matches_anything |= rule.decision.is_anything();
            seen.push(label);
        }

        let back_matches_anything = routes.back.as_ref().is_some_and(|back| back.decision.is_anything());

        if *name == core.first && routes.rules.is_empty() && !routes.ends {
            warnings.push(format!(
                "Screen `{screen}` only goes back, but it is the first screen, so there is nothing to go back to."
            ));
        } else if !matches_anything && !back_matches_anything && !routes.ends {
            warnings.push(format!(
                "Screen `{screen}` has no `otherwise`, so an answer that matches no rule ends the session with an error."
            ));
        }
    }

    warnings
}

pub(crate) fn graph(core: &Core) -> String {
    let mut lines = vec!["stateDiagram-v2".to_owned(), format!("[*] --> {}", id(&core.first))];
    let mut goes_back = false;

    for (name, known) in known(core) {
        let from = id(name);

        let Some(routes) = &known.routes else {
            lines.push(format!("{from} : {} (action)", short(name)));
            lines.extend(known.opens.iter().map(|to| format!("{from} --> {}", id(to))));

            continue;
        };

        lines.push(format!("{from} : {}", short(name)));

        for rule in &routes.rules {
            lines.push(format!("{from} --> {} : {}", id(&rule.to.name), escape(&rule.decision.describe())));
        }

        if let Some(back) = &routes.back {
            goes_back = true;
            lines.push(format!("{from} --> previous : {}", escape(&back.decision.describe())));
        }

        if routes.ends {
            lines.push(format!("{from} --> [*]"));
        }
    }

    if goes_back {
        lines.push("previous : Previous screen".to_owned());
    }

    lines.join("\n")
}

fn known(core: &Core) -> impl Iterator<Item = (&String, &Known)> {
    core.order.iter().filter_map(|name| core.nodes.get_key_value(name))
}

/// `my_app::screens::Welcome` becomes `Welcome`.
fn short(name: &str) -> &str {
    let path = name.split('<').next().unwrap_or(name);
    let start = path.rfind("::").map_or(0, |at| at + 2);

    &name[start..]
}

fn id(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect()
}

/// Mermaid reads these characters as its own syntax.
fn escape(label: &str) -> String {
    label.chars().fold(String::new(), |mut escaped, c| {
        if matches!(c, ':' | ';' | '<' | '>' | '#') {
            write!(escaped, "#{};", u32::from(c)).expect("writing to a String never fails");
        } else {
            escaped.push(c);
        }

        escaped
    })
}
