//! The printed form of a program's meshes ([`crate::meshes`]): each by its
//! number with its implementations and what a key takes, the asks of each body
//! that has one, and what each run lays out. Part of [`super`], whose form it
//! follows.
//!
//! A program that asks no mesh in a run prints nothing here.

use std::collections::BTreeSet;
use std::fmt::Write;

use hgl_analyser::canonical::canonical;
use hgl_analyser::{Program, ServiceInstances};

use super::at;
use crate::Lowered;
use crate::meshes::{Mesh, View};
use crate::services::{AskPath, BodyId, Id};

/// Adds the meshes of `lowered` to `out`.
pub(super) fn meshes(out: &mut String, lowered: &Lowered) {
    let meshes = &lowered.meshes;
    if meshes.all().is_empty() {
        return;
    }
    let program = lowered.program;
    let _ = writeln!(out, "=== meshes {}", meshes.all().len());
    for (number, mesh) in meshes.all().iter().enumerate() {
        let name = program.instance_text(mesh.mesh, &mesh.generics, &mesh.type_packs);
        let module = &program.modules[mesh.mesh.0].path;
        let _ = writeln!(
            out,
            "#{number} {module}::{name} in {}",
            view(program, mesh.view)
        );
        self::mesh(out, lowered, mesh);
    }
    for (body, sites) in lowered.services.bodies() {
        if sites.asks.is_empty() {
            continue;
        }
        let _ = writeln!(out, "--- asks of {}", self::body(lowered, body));
        for ask in &sites.asks {
            let path = match &ask.path {
                AskPath::Unwritten => String::new(),
                AskPath::Written(path) => format!(" at {path:?}"),
                AskPath::Unread => " at a path not known".to_string(),
            };
            let child = ask
                .child
                .map_or(String::new(), |child| format!(" in child {child}"));
            let _ = writeln!(
                out,
                "  {}{path}{child} {}",
                declaration(program, ask.mesh),
                at(ask.at)
            );
        }
    }
    for run in meshes.runs() {
        let _ = writeln!(out, "--- run of {} {}", view(program, run.view), at(run.at));
        let unknown = if run.unknown { " and more" } else { "" };
        let _ = writeln!(out, "  outside {}{unknown}", numbers(&run.outside));
        for (number, asked) in &run.in_line {
            let _ = writeln!(out, "  #{number} asks {}", numbers(asked));
        }
        for group in &run.groups {
            let meshes = group.meshes.iter().map(|&mesh| declaration(program, mesh));
            let _ = writeln!(out, "  host of {}", meshes.collect::<Vec<_>>().join(", "));
        }
    }
}

/// The implementations of a mesh, and what a key takes.
fn mesh(out: &mut String, lowered: &Lowered, mesh: &Mesh) {
    for (place, implementation) in mesh.implementations.iter().enumerate() {
        let written = match implementation.body {
            Some(body) => self::body(lowered, body),
            None => format!(
                "{} with no instance",
                declaration(lowered.program, implementation.declaration)
            ),
        };
        let key = implementation
            .key
            .map_or(String::new(), |key| format!(" key p{key}"));
        let form = if implementation.declaration == mesh.mesh {
            "block"
        } else {
            "candidate"
        };
        let _ = writeln!(out, "  {place} {form} {written}{key}");
    }
    for (ty, chosen) in &mesh.choices {
        let ty = canonical(lowered.program, ty).unwrap_or_else(|| ty.to_string());
        let _ = writeln!(out, "  {ty} takes {chosen}");
    }
    match mesh.default {
        Some(chosen) if mesh.choices.is_empty() => {
            let _ = writeln!(out, "  each key takes {chosen}");
        }
        Some(chosen) => {
            let _ = writeln!(out, "  any other takes {chosen}");
        }
        None => {
            let _ = writeln!(out, "  any other fails");
        }
    }
}

fn declaration(program: &Program, (module, declaration): Id) -> String {
    let unit = &program.modules[module];
    format!("{}::{}", unit.path, unit.declarations[declaration].name)
}

fn body(lowered: &Lowered, body: BodyId) -> String {
    let program = lowered.program;
    match body {
        BodyId::Declared(id) => declaration(program, id),
        BodyId::Instance(position) => {
            let instance = lowered.instances.at(position);
            instance.map_or_else(String::new, |instance| {
                let name = declaration(program, instance.key().declaration);
                format!("{name} `{}`", instance.suffix)
            })
        }
    }
}

/// `m test 't'`, or `m` for an application.
fn view(program: &Program, (module, test): View) -> String {
    let unit = &program.modules[module];
    match test {
        Some(test) => format!("{} test `{}`", unit.path, unit.tests[test].name),
        None => unit.path.clone(),
    }
}

/// `#1 #4`, or `nothing`.
fn numbers(meshes: &BTreeSet<usize>) -> String {
    if meshes.is_empty() {
        return "nothing".to_string();
    }
    let all: Vec<String> = meshes.iter().map(|number| format!("#{number}")).collect();
    all.join(" ")
}
