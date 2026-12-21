//! Gates de arquitectura verificables en compilación.
//!
//! Cada regla existe porque su violación rompe una garantía de producto, no
//! porque sea una preferencia de estilo. El comentario de cada regla dice
//! qué garantía protege.
#![allow(clippy::module_name_repetitions)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use anyhow::{bail, Context, Result};
use cargo_metadata::{DependencyKind, Metadata, Package, PackageId};

/// Ejecuta todas las reglas. Falla en la primera violación.
///
/// # Errors
///
/// Devuelve un error describiendo la regla violada y el crate culpable.
pub fn run_all(meta: &Metadata) -> Result<()> {
    assert_workspace_acyclic(meta)?;
    assert_no_secret_in_client(meta)?;
    assert_no_gateway_linkage(meta)?;
    assert_core_is_no_std(meta)?;
    assert_client_has_no_server_deps(meta)?;
    assert_receipt_is_minimal(meta)?;
    assert_no_std_crates_declare_deps_directly(meta)?;
    report_ok();
    Ok(())
}

// The gate's human-readable report is its CLI contract.
#[allow(clippy::print_stdout)]
fn report_ok() {
    println!("arch: todas las reglas pasan");
}

// ---------------------------------------------------------------------------
// Grafo
// ---------------------------------------------------------------------------

/// Construye el grafo de dependencias normales y de build del workspace.
///
/// Las dev-dependencies se excluyen a propósito: no entran en el binario
/// shipped, igual que en el gate de `NexusZT`.
fn workspace_graph(meta: &Metadata) -> BTreeMap<String, BTreeSet<String>> {
    let by_id: BTreeMap<&PackageId, &Package> = meta.packages.iter().map(|p| (&p.id, p)).collect();
    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for pkg in meta.workspace_packages() {
        let mut edges = BTreeSet::new();
        for dep in &pkg.dependencies {
            if !matches!(dep.kind, DependencyKind::Normal | DependencyKind::Build) {
                continue;
            }
            // Solo aristas dentro del workspace: las externas las audita cargo-deny.
            if let Some(node) = meta.resolve.as_ref().and_then(|r| {
                r.nodes
                    .iter()
                    .find(|n| by_id.get(&n.id).is_some_and(|p| p.name == dep.name))
            }) {
                if let Some(p) = by_id.get(&node.id) {
                    if meta.workspace_packages().iter().any(|w| w.id == p.id) {
                        edges.insert(p.name.to_string());
                    }
                }
            }
        }
        graph.insert(pkg.name.to_string(), edges);
    }
    graph
}

/// Clausura transitiva desde `root`, incluyendo `root`.
fn closure(graph: &BTreeMap<String, BTreeSet<String>>, root: &str) -> Result<BTreeSet<String>> {
    if !graph.contains_key(root) {
        bail!("crate `{root}` no está en el workspace");
    }
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::from([root.to_owned()]);
    while let Some(name) = queue.pop_front() {
        if !seen.insert(name.clone()) {
            continue;
        }
        if let Some(edges) = graph.get(&name) {
            queue.extend(edges.iter().cloned());
        }
    }
    Ok(seen)
}

// ---------------------------------------------------------------------------
// REGLA 1 — Aciclicidad
// Protege: que el build no dependa del orden de compilación.
// ---------------------------------------------------------------------------

/// Verifica que el grafo de crates del workspace es acíclico.
///
/// # Errors
///
/// Falla nombrando el ciclo detectado.
pub fn assert_workspace_acyclic(meta: &Metadata) -> Result<()> {
    let graph = workspace_graph(meta);
    let mut state: BTreeMap<String, u8> = BTreeMap::new(); // 0=visitando 1=hecho
    for root in graph.keys() {
        let mut stack = vec![(root.clone(), false)];
        while let Some((name, exiting)) = stack.pop() {
            if exiting {
                state.insert(name.clone(), 1);
                continue;
            }
            match state.get(&name) {
                Some(1) => continue,
                Some(0) => bail!("architecture violation: ciclo que incluye `{name}`"),
                _ => {}
            }
            state.insert(name.clone(), 0);
            stack.push((name.clone(), true));
            if let Some(edges) = graph.get(&name) {
                for e in edges {
                    stack.push((e.clone(), false));
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// REGLA 2 — El secreto nunca llega al cliente  ← LA REGLA CENTRAL
//
// Protege: RN-02 / RS-02. El KKG (ontología de alérgenos), el motor de
// seguridad y el servidor son el foso. Si un crate de cliente los linkea
// transitivamente, el WASM contiene el secreto y el foso desaparece.
//
// Análogo exacto de assert_sentinel_binary_linkage en NexusZT.
// ---------------------------------------------------------------------------

/// Verifica que ningún crate de cliente alcanza los crates secretos.
///
/// # Errors
///
/// Falla listando los crates secretos alcanzados desde cada cliente.
pub fn assert_no_secret_in_client(meta: &Metadata) -> Result<()> {
    let graph = workspace_graph(meta);
    let clients = ["sazn-web", "sazn-client", "sazn-mcp"];
    let forbidden = ["sazn-kkg", "sazn-safety", "sazn-server", "sazn-nexus"];
    let mut violations: Vec<String> = Vec::new();
    for client in clients {
        if !graph.contains_key(client) {
            continue; // aún no creado; el gate no bloquea el arranque
        }
        let reach = closure(&graph, client)?;
        for bad in forbidden {
            if reach.contains(bad) {
                violations.push(format!("`{client}` alcanza transitivamente `{bad}`"));
            }
        }
    }
    if !violations.is_empty() {
        violations.sort();
        bail!(
            "architecture violation: el secreto llega al cliente:\n  {}",
            violations.join("\n  ")
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// REGLA 3 — Nadie linkea nexus-gateway
//
// Protege: la clausura de dependencias de NexusZT. Linkear su gateway
// arrastraría su closure al proceso de SAZN y acoplaría dos fronteras de
// confianza. La integración es HTTP (sidecar), no FFI.
// ---------------------------------------------------------------------------

/// Verifica que ningún crate del workspace depende de `nexus-gateway`.
///
/// # Errors
///
/// Falla nombrando el crate que lo linkea.
pub fn assert_no_gateway_linkage(meta: &Metadata) -> Result<()> {
    for pkg in meta.workspace_packages() {
        for dep in &pkg.dependencies {
            if dep.name == "nexus-gateway" {
                bail!(
                    "architecture violation: `{}` linkea `nexus-gateway`. \
                     La integración con NexusZT es HTTP sidecar, no librería.",
                    pkg.name
                );
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// REGLA 4 — El core es no_std
//
// Protege: RS-01. Un solo motor, dos targets. Si sazn-core arrastra std,
// no compila a wasm32-unknown-unknown sin runtime y la promesa de
// "una sola implementación" se rompe.
// ---------------------------------------------------------------------------

/// Verifica que los crates de dominio no dependen de crates de plataforma.
///
/// # Errors
///
/// Falla nombrando la dependencia de plataforma encontrada.
pub fn assert_core_is_no_std(meta: &Metadata) -> Result<()> {
    let no_std_crates = ["sazn-core", "sazn-kkg", "sazn-safety", "sazn-proto"];
    let platform = [
        "tokio",
        "axum",
        "sqlx",
        "reqwest",
        "tower",
        "tower-http",
        "leptos",
        "leptos_axum",
        "web-sys",
        "js-sys",
        "rexie",
        "tracing-subscriber",
        "hickory-resolver",
        "governor",
    ];
    for pkg in meta.workspace_packages() {
        if !no_std_crates.contains(&pkg.name.as_str()) {
            continue;
        }
        for dep in &pkg.dependencies {
            if platform.contains(&dep.name.as_str()) {
                bail!(
                    "architecture violation: `{}` (no_std) depende de `{}` (plataforma)",
                    pkg.name,
                    dep.name
                );
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// REGLA 5 — El cliente no arrastra el stack de servidor
//
// Protege: el tamaño del WASM y la superficie de ataque del cliente.
// ---------------------------------------------------------------------------

/// Verifica que los crates de cliente no dependen del stack de servidor.
///
/// # Errors
///
/// Falla nombrando la dependencia prohibida.
pub fn assert_client_has_no_server_deps(meta: &Metadata) -> Result<()> {
    let clients = ["sazn-web", "sazn-client", "sazn-mcp"];
    let server_only = [
        "sqlx",
        "tokio",
        "hickory-resolver",
        "governor",
        "openidconnect",
    ];
    for pkg in meta.workspace_packages() {
        if !clients.contains(&pkg.name.as_str()) {
            continue;
        }
        for dep in &pkg.dependencies {
            if server_only.contains(&dep.name.as_str()) {
                bail!(
                    "architecture violation: cliente `{}` depende de `{}` (solo servidor)",
                    pkg.name,
                    dep.name
                );
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// REGLA 6 — sazn-receipt es mínimo
//
// Protege: que el crate que verifica recibos pueda compilarse a WASM.
// Si arrastra el stack de servidor, el cliente no puede verificar offline.
// ---------------------------------------------------------------------------

/// Verifica que `sazn-receipt` solo depende de lo mínimo verificable.
///
/// # Errors
///
/// Falla listando las dependencias fuera de la lista permitida.
pub fn assert_receipt_is_minimal(meta: &Metadata) -> Result<()> {
    let allowed = [
        "nexus-acp",
        "serde",
        "serde_json",
        "sha2",
        "ed25519-dalek",
        "thiserror",
        "sazn-proto",
        "sazn-core",
        "zeroize",
    ];
    for pkg in meta.workspace_packages() {
        if pkg.name != "sazn-receipt" {
            continue;
        }
        for dep in &pkg.dependencies {
            if !matches!(dep.kind, DependencyKind::Normal) {
                continue;
            }
            if !allowed.contains(&dep.name.as_str()) {
                bail!(
                    "architecture violation: `sazn-receipt` depende de `{}`, \
                     fuera de la lista mínima. El cliente debe poder verificar offline.",
                    dep.name
                );
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// REGLA 7 — Los crates no_std declaran deps directamente
//
// Protege: contra la trampa VERIFICADA de edition 2021. Cargo ignora
// `default-features = false` en deps heredadas del workspace. nx-assurance
// lo documenta en su propio manifest. Si un crate no_std hereda serde del
// workspace, entra serde con std y el build wasm falla de forma confusa.
// ---------------------------------------------------------------------------

/// Verifica que los crates `no_std` no heredan dependencias del workspace.
///
/// # Errors
///
/// Falla nombrando la dependencia heredada.
pub fn assert_no_std_crates_declare_deps_directly(meta: &Metadata) -> Result<()> {
    let no_std_crates = ["sazn-core", "sazn-kkg", "sazn-safety"];
    for pkg in meta.workspace_packages() {
        if !no_std_crates.contains(&pkg.name.as_str()) {
            continue;
        }
        let manifest = std::fs::read_to_string(&pkg.manifest_path)
            .with_context(|| format!("leer {}", pkg.manifest_path))?;
        // Buscar la sección [dependencies] y detectar `.workspace = true`
        let Some(start) = manifest.find("[dependencies]") else {
            continue;
        };
        let rest = &manifest[start..];
        let end = rest[1..].find("\n[").map_or(rest.len(), |i| i + 1);
        let section = &rest[..end];
        for line in section.lines() {
            let t = line.trim();
            if t.starts_with('#') || t.is_empty() {
                continue;
            }
            if t.contains("workspace") && t.contains("true") {
                bail!(
                    "architecture violation: `{}` hereda una dep del workspace (`{t}`). \
                     Bajo edition 2021 Cargo ignora default-features=false en deps \
                     heredadas. Declárala directamente con default-features = false.",
                    pkg.name
                );
            }
        }
    }
    Ok(())
}
