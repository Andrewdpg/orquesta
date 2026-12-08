//! Preparing the environment: proposing it, testing it and managing its services.

use crate::cli::{Services, ServicesAction};
use crate::error::{Output, R};
use crate::say::queries::{Prepare as Say, ServiceAction};
use orquesta_core::Locale;
use orquesta_env::services;
use std::path::Path;

/// Shows what is still to accept: the host runs these files (`docker build`) or they expose host
/// variables to a service. With `--yes`, the owner accepts it (`client::direct`).
pub fn accept(root: &Path, language: Locale) -> R<Output> {
    let pieces = orquesta_engine::preparation::to_accept(root)?;
    if pieces.is_empty() {
        println!("{}", Say::AlreadyAccepted.text(language));
        return Ok(Output::ok());
    }
    for (name, text) in &pieces {
        println!("--- .orquesta/{name} ---\n{text}");
    }
    println!("{}", Say::WhatTheHostWouldDo.text(language));
    Ok(Output::with_code(3))
}

pub fn services(root: &Path, a: Services, language: Locale) -> R<Output> {
    let (done_count, what) = match a.action {
        ServicesAction::Up { name } => (
            services::bring_up(root, name.as_deref())?,
            ServiceAction::Up,
        ),
        ServicesAction::Down { name } => (
            services::stop_service(root, name.as_deref())?,
            ServiceAction::Down,
        ),
        ServicesAction::Restore { name } => (
            services::restore(root, name.as_deref())?,
            ServiceAction::Restore,
        ),
        // Recreate deletes the service's data: the owner does it (`client::dispatch`).
        ServicesAction::Recreate { .. } => {
            unreachable!("the owner dispatches it: `client::dispatch`")
        }
        ServicesAction::State { name } => {
            for (n, state, direction) in services::state(root, name.as_deref())? {
                println!("{n:<20} {state:<14} {direction}");
            }
            return Ok(Output::ok());
        }
    };
    for name in done_count {
        println!(
            "{}",
            Say::Service {
                name: &name,
                action: what
            }
            .text(language)
        );
    }
    Ok(Output::ok())
}
