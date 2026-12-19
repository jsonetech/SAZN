# SAZN · Reescriturа comрlеtа еn Rust
## RЕSРUEЅTA 1 de 3 · El еѕquеlеto mecánicо y еl cοntratο de сοnstruссіón

**Entrego aquí:** `Cargo.toml` raíz · `xtask/src/arch.rs` (el gate, ejecutable) · `BLUEPRINT.md` (contrato maestro + fases R0–R13).

**Respuesta 2:** `SAFETY.md` (motor + KKG + HCS + RTS + Sanity,︇ cuantizado) · `TRUST.md` (integración NexusZT) · `crates/sazn-core/src/*` (tipos y aritmética,︌ completos).

**Respuesta 3:** `DESIGN.md` (sistema visual web-first) · `SOCIAL.md` (las 40+ features del brainstorming) · `ANEXO-A.md` (server + web + Cook Mode + planes de features).‭

**Antes de empezar,‌ tres hechos verificados que condicionan todo:**

| Verificado en NexusZT | Consecuencia para SAZN |
|---|---|
| `sort_and_check_value` rechaza no-i64/u64 con **`FloatForbidden`** | **todo número se cuantiza a entero.** Sin esto, ningún recibo se canonicaliza |
| `nexus-acp` tiene **exactamente 5 deps** + `#![forbid(unsafe_code)]` + `#![deny(missing_docs)]` | SAZN lo linkea como librería de tipos. El gate propio replica esa técnica |
| `nexus-acp-wire/src/proxy.rs:1570/1583/1593` — **3 `Mutex::lock().unwrap()`** | **SAZN prohíbe `unwrap` en locks por lint.** Un panic aislado no puede tumbar el servidor |

---

````toml
# ============================================================================
# SAZN — Workspace raíz
# Árbitro de versiones. Prohibido declarar versiones fuera de este archivo.
# Renombrado: SAZÓN → SAZN (sin tilde, ASCII, válido como crate name).
# ============================================================================

[workspace]
resolver = "2"
members = [
    "crates/sazn-core",       # no_std + alloc: cantidades, unidades, escalado, detectores
    "crates/sazn-kkg",        # no_std + alloc: ontología, alérgenos, sustituciones   ← SECRETO
    "crates/sazn-safety",     # no_std + alloc: motor determinista, HCS, Sanity, RTS  ← SECRETO
    "crates/sazn-receipt",    # tipos de recibo + verificación (deps: nexus-acp)
    "crates/sazn-proto",      # DTOs del wire, compartidos cliente/servidor
    "crates/sazn-server",     # Axum + sqlx + orquestador                             ← SECRETO
    "crates/sazn-client",     # estado local, IndexedDB, cola de sync (wasm)
    "crates/sazn-web",        # Leptos SSR + hydrate
    "crates/sazn-nexus",      # cliente HTTP del trust layer
    "xtask",                  # gates de arquitectura
]

[workspace.package]
version = "0.1.0"
edition = "2021"
rust-version = "1.90"
license = "MIT"
repository = "https://github.com/jsonetech/SAZ-N"
authors = ["jsonetech"]

# ---------------------------------------------------------------------------
# DECISIÓN DE EDICIÓN Y RESOLVER (registrar en docs/DECISIONS.md)
#
# edition 2021 + resolver 2: es lo que NexusZT usa a nivel de workspace
# (verificado). NexusZT tiene edition 2024 solo en nexus-sentinel.
#
# 🔴 TRAMPA CONOCIDA Y VERIFICADA: bajo edition 2021, Cargo IGNORA
# `default-features = false` en dependencias heredadas del workspace.
# El comentario literal de nx-assurance/Cargo.toml lo documenta.
#
# Consecuencia: los crates no_std (sazn-core, sazn-kkg, sazn-safety)
# declaran sus dependencias DIRECTAMENTE con default-features = false,
# NO vía `dep.workspace = true`. El gate `assert_no_std_paths` lo verifica.
# ---------------------------------------------------------------------------

[workspace.dependencies]
# --- Cripto: MISMO proveedor que NexusZT (verificado 1.20.0) ---
aws-lc-rs        = { version = "1.20.0", default-features = false }
ed25519-dalek    = { version = "2", default-features = false, features = ["alloc", "zeroize"] }
sha2             = { version = "0.10", default-features = false }
zeroize          = { version = "1", default-features = false, features = ["derive"] }

# --- Serialización: coincide con nexus-acp (preserve_order verificado) ---
serde            = { version = "1", default-features = false, features = ["derive", "alloc"] }
serde_json       = { version = "1", default-features = false, features = ["alloc", "preserve_order"] }
thiserror        = { version = "2", default-features = false }

# --- Tipos compartidos con NexusZT ---
# ⚠️ VERIFICAR ANTES DE USAR: ¿nexus-acp está publicado en crates.io, tiene tag
# estable, o solo es consumible por path? Sin resolver esto, sazn-receipt no
# compila y el contrato compartido se cae a JSON duplicado a mano.
# nexus-acp = { git = "https://github.com/jsonetech/NexusZT", tag = "vX.Y.Z" }

# --- Servidor (solo sazn-server) ---
tokio            = { version = "1", features = ["rt-multi-thread", "macros", "signal", "time", "sync"] }
axum             = { version = "0.8", default-features = false, features = ["http1", "json", "query", "tokio", "tower-log"] }
tower            = { version = "0.5" }
tower-http       = { version = "0.6", features = ["trace", "cors", "limit", "timeout", "request-id"] }
sqlx             = { version = "0.8", default-features = false, features = ["runtime-tokio", "tls-rustls", "postgres", "uuid", "chrono", "json", "migrate", "macros"] }
reqwest          = { version = "0.12", default-features = false, features = ["rustls-tls", "json", "gzip"] }
tracing          = { version = "0.1" }
tracing-subscriber = { version = "0.3", features = ["env-filter", "json"] }
uuid             = { version = "1", features = ["v4", "serde"] }
chrono           = { version = "0.4", default-features = false, features = ["serde", "clock"] }
openidconnect    = { version = "4" }
jsonwebtoken     = { version = "9" }
governor         = { version = "0.8" }          # rate limit
scraper          = { version = "0.20" }         # JSON-LD / microdatos
url              = { version = "2" }
ipnet            = { version = "2" }            # SSRF
hickory-resolver = { version = "0.25" }         # DNS re-validation

# --- Cliente web (solo sazn-web / sazn-client) ---
leptos           = { version = "0.7" }          # ⚠️ VERIFICAR versión estable
leptos_axum      = { version = "0.7" }
leptos_router    = { version = "0.7" }
wasm-bindgen     = { version = "0.2" }
web-sys          = { version = "0.3" }
js-sys           = { version = "0.3" }
gloo-timers      = { version = "0.3", features = ["futures"] }
rexie            = { version = "0.6" }          # IndexedDB
console_error_panic_hook = { version = "0.1" }

# --- Tests y benches ---
proptest         = { version = "1" }
insta            = { version = "1", features = ["json"] }
criterion        = { version = "0.5", default-features = false }
tokio-test       = { version = "0.4" }

# ---------------------------------------------------------------------------
# Perfiles
# ---------------------------------------------------------------------------
[profile.dev]
debug = 1                 # line tables; sin inspección fina de variables
incremental = false       # misma decisión que NexusZT PR #24: disco antes que velocidad

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
strip = false             # 🔴 los símbolos son necesarios para perf/flamegraph
panic = "unwind"          # el servidor debe poder recuperar un handler

[profile.wasm-release]
inherits = "release"
opt-level = "z"           # tamaño antes que velocidad en el cliente
lto = "fat"
panic = "abort"           # sin unwind en wasm
strip = true

[profile.bench]
inherits = "release"
debug = 1                 # perf necesita line tables

# ---------------------------------------------------------------------------
# Lints de workspace — el estándar NexusZT, sin excepción
# ---------------------------------------------------------------------------
[workspace.lints.rust]
unsafe_code = "forbid"
missing_docs = "deny"
unused_qualifications = "warn"

[workspace.lints.clippy]
all = { level = "deny", priority = -1 }
pedantic = { level = "warn", priority = -1 }
# 🔴 Los cuatro que NexusZT mantiene en cero en receipt.rs (1.440 líneas)
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"
todo = "deny"
unimplemented = "deny"
# 🔴 El defecto verificado en proxy.rs:1570/1583/1593
mutex_atomic = "deny"
await_holding_lock = "deny"
# Higiene de dominio
float_cmp = "deny"              # RS-04: no hay floats que comparar
cast_possible_truncation = "deny"
indexing_slicing = "deny"
integer_division = "warn"
missing_errors_doc = "deny"
missing_panics_doc = "deny"
dbg_macro = "deny"
print_stdout = "deny"           # usar tracing
print_stderr = "deny"
````

---

````rust
// ============================================================================
// xtask/src/arch.rs — EL GATE DE ARQUITECTURA DE SAZN
//
// Misma técnica que el `assert_sentinel_binary_linkage` de NexusZT (verificado:
// clausura transitiva sobre `cargo metadata`, lista prohibida explícita).
//
// Ejecutar: cargo run -p xtask -- arch
// Sale con código != 0 si cualquier regla se rompe. Es un gate de CI.
// ============================================================================

//! Gates de arquitectura verificables en compilación.
//!
//! Cada regla existe porque su violación rompe una garantía de producto, no
//! porque sea una preferencia de estilo. El comentario de cada regla dice
//! qué garantía protege.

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
    println!("arch: todas las reglas pasan");
    Ok(())
}

// ---------------------------------------------------------------------------
// Grafo
// ---------------------------------------------------------------------------

/// Construye el grafo de dependencias normales y de build del workspace.
///
/// Las dev-dependencies se excluyen a propósito: no entran en el binario
/// shipped, igual que en el gate de NexusZT.
fn workspace_graph(meta: &Metadata) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let by_id: BTreeMap<&PackageId, &Package> =
        meta.packages.iter().map(|p| (&p.id, p)).collect();
    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for pkg in meta.workspace_packages() {
        let mut edges = BTreeSet::new();
        for dep in &pkg.dependencies {
            if !matches!(dep.kind, DependencyKind::Normal | DependencyKind::Build) {
                continue;
            }
            // Solo aristas dentro del workspace: las externas las audita cargo-deny.
            if let Some(node) = meta.resolve.as_ref().and_then(|r| {
                r.nodes.iter().find(|n| {
                    by_id.get(&n.id).is_some_and(|p| p.name == dep.name)
                })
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
    Ok(graph)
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
    let graph = workspace_graph(meta)?;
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
    let graph = workspace_graph(meta)?;
    let clients = ["sazn-web", "sazn-client"];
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
        "tokio", "axum", "sqlx", "reqwest", "tower", "tower-http",
        "leptos", "leptos_axum", "web-sys", "js-sys", "rexie",
        "tracing-subscriber", "hickory-resolver", "governor",
    ];
    for pkg in meta.workspace_packages() {
        if !no_std_crates.contains(&pkg.name.as_str()) {
            continue;
        }
        for dep in &pkg.dependencies {
            if platform.contains(&dep.name.as_str()) {
                bail!(
                    "architecture violation: `{}` (no_std) depende de `{}` (plataforma)",
                    pkg.name, dep.name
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
    let clients = ["sazn-web", "sazn-client"];
    let server_only = ["sqlx", "tokio", "hickory-resolver", "governor", "openidconnect"];
    for pkg in meta.workspace_packages() {
        if !clients.contains(&pkg.name.as_str()) {
            continue;
        }
        for dep in &pkg.dependencies {
            if server_only.contains(&dep.name.as_str()) {
                bail!(
                    "architecture violation: cliente `{}` depende de `{}` (solo servidor)",
                    pkg.name, dep.name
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
        "nexus-acp", "serde", "serde_json", "sha2", "ed25519-dalek",
        "thiserror", "sazn-proto", "sazn-core", "zeroize",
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
        let Some(start) = manifest.find("[dependencies]") else { continue };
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
````

---

````markdown
# SAZN — BLUEPRINT.md
## Contrato maestro de construcción · Rust puro · Web-first · Atestado verificable

**Sustituye a:** Master Prompt v8.0 (Capas A–I), Anexo A, Anexo B.
**Nombre:** SAZN (antes SAZÓN). ASCII, sin tilde, válido como crate name y como dominio.
**Árbitro físico:** el código. Si este documento difiere del código, manda el código
y se corrige el documento con entrada en `docs/DECISIONS.md`.
**Árbitro de versiones:** `Cargo.toml` raíz. Prohibido declarar versiones fuera de él.
**Precedencia:** seguridad y privacidad > SAFETY.md > TRUST.md > este documento > preferencias del agente.

---

## 0. VARIABLES DE CONFIGURACIÓN — PUNTO ÚNICO DE VERDAD

### 0.1 Lo que el cliente puede contener

```rust
// crates/sazn-client/src/config.rs
//! Configuración pública del cliente. Nada de esto es secreto.

/// Nombre y versiones que el cliente muestra. Nunca IDs de modelo.
pub const APP_NAME: &str = "SAZN";
pub const DEFAULT_LOCALE: &str = "es";
pub const LOCALES: [&str; 3] = ["es", "ca", "en"];
pub const UNITS: &str = "metric";

/// Versiones que el cliente usa para detectar caché caducada.
/// Las emite el servidor; el cliente las compara, no las decide.
pub const CLIENT_CORE_VERSION: &str = "sazn-core-0.1.0";

/// Ventana de frescura del veredicto cacheado. Pasada esta ventana,
/// el cliente muestra Unknown. Nunca Safe por defecto.
pub const MAX_VERDICT_AGE_DAYS: u16 = 7;

/// Papelera.
pub const TRASH_RETENTION_DAYS: u16 = 30;

/// El base URL se inyecta en build, no se hardcodea.
pub fn backend_base_url() -> &'static str {
    option_env!("SAZN_BACKEND_URL").unwrap_or("http://127.0.0.1:3000")
}
```

**🔴 PROHIBIDO en cualquier crate de cliente** (`sazn-web`, `sazn-client`):

- claves de API, `GEMINI_API_KEY`, secretos de cualquier proveedor
- IDs de modelo concretos (`gemini-…`, `claude-…`, `gpt-…`)
- precios, cupos, pesos de RTS, umbrales de confianza
- la tabla de alérgenos, la ontología de ingredientes, las sustituciones
- cualquier prompt o fragmento de prompt

**El gate `assert_no_secret_in_client` lo hace mecánico. La auditoría del WASM lo respalda.**

### 0.2 Lo que solo el servidor contiene

```rust
// crates/sazn-server/src/config.rs
//! Configuración del servidor. Este crate nunca llega al cliente.

pub struct AppConfig {
    pub core_version: &'static str,       // "sazn-core-0.1.0"
    pub safety_version: &'static str,     // "safety-1.0.0"
    pub knowledge_version: &'static str,  // "kkg-1.0.0"
    pub prompt_registry_version: &'static str,
    pub ai_timeout_ms: AiTimeouts,
    pub ai_retries: u8,
    pub nexus_base_url: String,           // sidecar HTTP
    pub nexus_timeout_ms: u64,
}

pub struct AiTimeouts { pub fast_ms: u64, pub reasoning_ms: u64 }

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            core_version: "sazn-core-0.1.0",
            safety_version: "safety-1.0.0",
            knowledge_version: "kkg-1.0.0",
            prompt_registry_version: "registry-1.0.0",
            ai_timeout_ms: AiTimeouts { fast_ms: 20_000, reasoning_ms: 60_000 },
            ai_retries: 1,
            nexus_base_url: "http://127.0.0.1:3002".to_owned(),
            nexus_timeout_ms: 5_000,
        }
    }
}
```

**Los umbrales viven en `sazn-safety`, no aquí.** El servidor los consume; el
cliente nunca los ve. Un solo punto de verdad por magnitud.

---

## 1. ROL Y OBJETIVO

Eres un ingeniero Rust senior. Construyes SAZN: una app de cocina confiable,
social y manos libres, con verificación de alérgenos por miembro del hogar
**y un atestado criptográfico de cada veredicto, verificable por un tercero
sin confiar en SAZN**.

### 1.1 Los cuatro objetivos de negocio que condicionan cada decisión

1. **Valor en el primer minuto.** Importar una receta y ver su verificación
   por miembro en < 30 s.
2. **Retención por hábito.** Plan semanal + lista de compra + cocinar.
3. **Monetización limpia.** Suscripción y créditos. Sin anuncios, sin tracking,
   sin patrones oscuros, **sin interrupciones en Cook Mode**.
4. **Foso doble.** El KKG + el motor determinista (secreto operativo) **y el
   atestado verificable** (lo que ningún competidor tiene).

### 1.2 La tesis que hace que Rust valga la pena aquí

El plan Kotlin tenía **tres implementaciones de la misma lógica de seguridad**:
Node (servidor), `SafetyEngine.kt` en `app/src/main/` (cliente Android), y
`packages/safety` (tests). Tres copias de una lógica cuya promesa es
«jamás afirmar seguro por error».

**En Rust, un crate `no_std + alloc` compila a nativo y a wasm32. Una sola
implementación. La duplicación desaparece por construcción, no por disciplina.**

### 1.3 Y el límite honesto

**El motor de seguridad tenía que estar en el servidor.** Verificado: estaba
en `app/src/main/java/com/sazon/core/domain/SafetyEngine.kt` — el teléfono del
usuario. Un cliente puede parchearse. Ningún atestado sobre un motor de cliente
es confiable. **Mover el motor al servidor es la precondición de todo lo demás.**

---

## 2. RESTRICCIONES TÉCNICAS NO NEGOCIABLES

| Área | Requisito | Gate |
|---|---|---|
| **Lenguaje** | Rust puro. Edition 2021, resolver 2, rust-version 1.90 | `cargo check --workspace` |
| **Un motor, dos targets** | `sazn-core`/`kkg`/`safety` son `no_std + alloc` | `cargo build -p sazn-core --target wasm32-unknown-unknown` |
| **El secreto no llega al cliente** | clausura transitiva | `cargo run -p xtask -- arch` |
| **Todo número es entero** | `ConfidenceBp`, `CentiStars`, `MicroUsd`, `Quantity{num,den}` | test: `canonical_strict` acepta el payload |
| **Cero `unwrap`/`expect`/`panic!`/`todo!`** | `#![deny(clippy::unwrap_used, …)]` | clippy `-D warnings` |
| **Cero `unsafe`** | `#![forbid(unsafe_code)]` en todos los crates salvo el adaptador WASM C-ABI | clippy + revisión |
| **Cero `unwrap` en locks** | `lock().unwrap_or_else(\|e\| e.into_inner())` o error tipado | lint `mutex_atomic` + revisión |
| **Servidor** | Axum + tokio + sqlx(Postgres). **Mismo framework que NexusZT** | — |
| **Cripto** | `aws-lc-rs 1.20.0`. **Mismo proveedor que NexusZT** | `cargo deny` |
| **Cliente web** | Leptos SSR + hydrate. WASM sin runtime | — |
| **Estado local web** | IndexedDB vía `rexie`. Cook Mode offline | E2E en modo avión |
| **Auth** | OIDC directo. Sin Firebase | — |
| **Tiempo real** | Postgres `LISTEN/NOTIFY` → SSE. Sin Firestore | — |
| **Pagos** | Stripe. Verificación de recibo en servidor | test con token reutilizado |
| **Integración NexusZT** | HTTP sidecar + `nexus-acp` como librería de tipos | gate `assert_no_gateway_linkage` |
| **i18n** | es (default), ca, en. Métrico por defecto | test de cobertura |
| **Privacidad** | sin anuncios, sin SDK de tracking, sin identificadores publicitarios | auditoría de deps |

### 2.1 Lo que se elimina del stack anterior, y por qué

| Fuera | Razón |
|---|---|
| Node.js | el servidor es Rust |
| Kotlin / Jetpack Compose / Room / Hilt / WorkManager | el cliente web es Leptos/WASM + IndexedDB |
| Firebase Auth / Firestore / App Check | OIDC + Postgres + rate limit propio. Tres proveedores menos |
| Play Billing 8 | es Android. Web usa Stripe |
| Koog / Dokimos / TestBalloon / Koin / KMP | el orquestador es Rust; los tests son `cargo test` + `proptest` |
| Llamatik / Gemini Nano | fuera de alcance web. Se reevalúa para móvil |
| **Todo el Anexo B (40 adopciones KMP)** | era la hoja de ruta de un stack que ya no existe |

**No es una pérdida neta.** Se cambia un ecosistema por otro. Lo que se gana:
una sola implementación del motor, tipos compartidos con NexusZT en compilación,
y `forbid(unsafe_code)` como garantía de memoria.

---

## 3. CÓMO TRABAJAR — CONTRATO DE EJECUCIÓN

### 3.1 Antes de escribir código, crea `/docs`

| Archivo | Contenido |
|---|---|
| `PLAN.md` | fases R0–R13 con criterios de aceptación |
| `ARCHITECTURE.md` | grafo de crates, flujo de datos, frontera cliente/servidor, presupuesto |
| `DECISIONS.md` | ADR corto por cada suposición y conflicto: contexto, decisión, consecuencias |
| `TODO.md` | todo lo no construido, priorizado |
| `SECURITY.md` | STRIDE breve, SSRF, prompt injection, abuso de presupuesto, custodia de claves |
| `SAFETY.md` | el contrato del motor (Respuesta 2) |
| `TRUST.md` | el contrato con NexusZT (Respuesta 2) |
| `DESIGN.md` | sistema visual (Respuesta 3) |
| `SOCIAL.md` | features sociales (Respuesta 3) |
| `PRIVACY.md` | RGPD, DPIA, inventario de proveedores, retención, k-anonimato |
| `EVALS.md` | cómo se mide la calidad de IA |
| `METRICS.md` | KPIs de negocio y coste |
| `RUNBOOK.md` | clave comprometida, fuga de prompt, sobrecoste, incidente de seguridad alimentaria |
| `LICENSES.md` | inventario de licencias de datos y dependencias |
| `STATE.md` | estado vivo del agente |

### 3.2 `docs/STATE.md` — estructura fija

```markdown
# STATE
- Fase actual: R?  | Última verificación: <fecha>
- Hecho y VERIFICADO: [lista con rutas de archivo]
- Hecho SIN verificar: [lista — sé explícito]
- En curso: [qué, por qué se detuvo]
- Bloqueos / dudas abiertas: [...]
- Decisiones nuevas (→ DECISIONS.md): [...]
- Comandos que pasan: [...]
- Deuda técnica conocida: [...]
```

### 3.3 Reglas de autonomía

1. **Ambigüedad:** decide con la opción más segura y reversible, regístrala en
   `DECISIONS.md`, sigue. **Pregunta solo si afecta a datos de salud, dinero,
   privacidad, o es irreversible.**
2. **Nada inventado.** No uses crates, versiones ni APIs que no hayas verificado.
   Si no puedes verificar una versión, márcala `# ⚠️ VERIFICAR` y sigue.
3. **Dependencias mínimas.** Cada crate nuevo se justifica en `DECISIONS.md` y
   pasa `cargo deny check bans sources licenses` **antes** de escribir código.
4. **Un hito por iteración.** Compila y ejecuta tests antes de pasar al siguiente.
5. **Si algo falla dos veces con el mismo enfoque, cambia de enfoque** y documéntalo.
6. **Nunca desactives tests, validaciones, reglas de seguridad ni el gate** para
   «hacer pasar» algo.
7. **Honestidad de estado:** distingue implementado-y-verificado,
   implementado-sin-verificar, y no-implementado.
8. **🔴 Regla de parada:** si una decisión depende de código que no has leído,
   **para y pide esa lectura.** No infieras del nombre. En la sesión de diseño
   se cometió ese error seis veces (`anda`, licencia SAM, `Unanchored`,
   `marginMode`, `CAPI`, `tests/proofs.rs`). No lo repitas.

### 3.4 Definition of Done por tarea

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run -p xtask -- arch
cargo deny check bans sources licenses
cargo build -p sazn-core --target wasm32-unknown-unknown
```

Más: accesibilidad revisada (ARIA + teclado), i18n en los 3 idiomas, los seis
estados de UI cubiertos (§9), entrada en `TODO.md` actualizada.

### 3.5 Al terminar cada hito, responde con

(a) qué funciona y está **verificado** · (b) qué está implementado **sin verificar** ·
(c) qué está pendiente o es riesgoso · (d) suposiciones · (e) pasos exactos para
verificar · (f) fase siguiente propuesta. **Sé franco.**

---

## 4. REGLAS INNEGOCIABLES RS-01 … RS-30

Heredan las RN del diseño original donde aplican a web, y añaden las propias de Rust.

| ID | Regla | Mecanismo | Gate |
|---|---|---|---|
| **RS-01** | Un solo motor, dos targets | `sazn-core` es `no_std + alloc` | build wasm32 |
| **RS-02** | El conocimiento secreto nunca sale del servidor | clausura transitiva | `xtask arch` regla 2 |
| **RS-03** | **El cliente no evalúa seguridad: verifica** | recibe veredicto firmado; lo verifica con la pubkey | test: sin red muestra cacheado o `Unknown`, nunca `Safe` |
| **RS-04** | **Todo número es entero** | `ConfidenceBp`, `CentiStars`, `MicroUsd`, `Quantity` | `canonical_strict` acepta el payload |
| **RS-05** | Cero `unwrap`/`expect`/`panic!`/`todo!` | `deny` en workspace lints | clippy |
| **RS-06** | Cero `unsafe` salvo el adaptador C-ABI | `forbid(unsafe_code)` | clippy |
| **RS-07** | **Cero `unwrap` en locks** | `unwrap_or_else(\|e\| e.into_inner())` | lint + revisión |
| **RS-08** | Cook Mode no se interrumpe | sin red, sin paywall, sin notificación | E2E modo avión |
| **RS-09** | La seguridad alimentaria es gratis, siempre | `PolicyEngine` del servidor | test: Free evalúa ilimitado |
| **RS-10** | Lo guardado nunca se bloquea | exportación, Cook Mode, borrado en Free | tests dedicados |
| **RS-11** | El atestado se verifica sin confiar en SAZN | bundle autocontenido | `verify-bundle.sh` sin el repo |
| **RS-12** | El conocimiento no se filtra por WASM | auditoría de `strings` sobre el `.wasm` | `scripts/audit-wasm.sh` |
| **RS-13** | Contenido sin textura de marca | tokens de superficie; craft solo en marca | lint de tokens |
| **RS-14** | Esquinas continuas en todo contenedor | `--radius-*` con superellipse CSS/SVG | revisión visual |
| **RS-15** | Una fuente de cuerpo + serif títulos + mono datos | Inter / Fraunces / JetBrains Mono | lint de tokens |
| **RS-16** | Escala de texto sin truncar datos críticos | Cook Mode ≥ 24 px, slider hasta 40 | test de reflow |
| **RS-17** | Movimiento con propósito, respetando `prefers-reduced-motion` | media query + tokens | test |
| **RS-18** | Feedback < 100 ms a input | optimistic UI + IndexedDB | medición |
| **RS-19** | IA solo en servidor | el cliente envía intenciones | auditoría WASM |
| **RS-20** | Ficheros con allowlist | MIME + extensión + tamaño, sin path traversal | test |
| **RS-21** | Higiene de dependencias | `cargo deny` + gate de deps sin usar | CI |
| **RS-22** | **Cook Mode always-on** | `navigator.wakeLock`, sin chrome, ≥ 64 px targets | E2E |
| **RS-23** | **Safety badge nunca solo color** | icono + texto + `aria-label` | test de accesibilidad |
| **RS-24** | **Cook Mode sin paywall ni upsell** | cero toast/modal/banner promocional | E2E |
| **RS-25** | Localización es/ca/en completa | sin strings hardcodeados; plurales ICU | test de cobertura |
| **RS-26** | Timer bar siempre accesible en Cook Mode | sticky bottom, `aria-live="assertive"` | test |
| **RS-27** | Safety status persistente en Cook Mode | pill si `Warning`/`Unknown`; **nunca bloquea** | test |
| **RS-28** | Cantidades nunca ambiguas | fracciones culinarias, redondeo, avisos no lineales | `proptest` |
| **RS-29** | **El VCR no implica seguridad para tu hogar** | dos números separados en la UI | test de render |
| **RS-30** | **k-anonimato antes de publicar un tally** | suprimir si el grupo < 50 hogares | test |

---

## 5. ARQUITECTURA — GRAFO Y FRONTERA

### 5.1 El grafo, y qué protege cada arista

```
                    sazn-core  (no_std, público)
                   /    |     \
                  /     |      \
        sazn-kkg   sazn-safety   sazn-proto
        (SECRETO)   (SECRETO)     (público)
              \        /              |
               \      /               |
          sazn-server            sazn-client
          (SECRETO)               (wasm, público)
               |                       |
        sazn-nexus ─────────────► sazn-web
               |
        nexus-acp (Apache-2.0, 5 deps)
               ⋮ HTTP sidecar
        NexusZT (proceso separado)
```

### 5.2 Qué vive dónde — la tabla que decide el diseño

| Componente | Servidor | Cliente WASM | Razón |
|---|---|---|---|
| Parser de cantidades («1 ½ tazas») | ✅ | ✅ | aritmética pura, sin secreto |
| Escalado + redondeo culinario | ✅ | ✅ | idem |
| Conversión de unidades | ✅ | ✅ | idem |
| Detectores de tiempo/temperatura | ✅ | ✅ | regex puro |
| Normalización NFKC / tildes | ✅ | ✅ | idem |
| **Ontología KKG** | ✅ | **❌** | es el foso |
| **Tabla de alérgenos** | ✅ | **❌** | es el foso |
| **Motor de seguridad** | ✅ | **❌** | el veredicto debe ser confiable |
| **HCS / Sanity / RTS** | ✅ | **❌** | usan el KKG |
| **Verificación de firma** | ✅ | **✅** | solo necesita la pubkey |
| **Verificación de prueba Merkle** | ✅ | **✅** | `nexus-acp::merkle` es público |
| Render, navegación, estado UI | ❌ | ✅ | |
| Cook Mode (pasos, timers) | ❌ | ✅ | offline |

### 5.3 🔴 La regla que hace compatible «offline» con «secreto»

**El cliente offline no evalúa: verifica.**

```
Servidor evalúa → firma → NexusZT encadena y ancla
                              ↓
Cliente recibe { verdict, receipt, pubkey_id } y cachea en IndexedDB
                              ↓
Sin red: VERIFICA LA FIRMA con la pubkey embebida en el WASM
         y muestra el veredicto cacheado con su fecha
                              ↓
Caché caducada (>7 días) o engine_version cambió → Unknown
```

**El cliente nunca necesita la tabla de alérgenos para saber que un veredicto
es auténtico. Solo necesita la clave pública.** Eso resuelve la tensión
offline-vs-secreto que el plan Kotlin no podía resolver.

---

## 6. CUANTIZACIÓN — RS-04 EN DETALLE

**Verificado:** `sort_and_check_value` de NexusZT rechaza todo número que no
sea i64/u64 con `FloatForbidden`. Por tanto:

| Magnitud | Tipo | Rango | Ejemplo |
|---|---|---|---|
| Confianza | `ConfidenceBp(u16)` | 0–10000 | 0.70 → `7000` |
| Coste IA | `MicroUsd(u64)` | — | $0.001908 → `1908` |
| Rating | `CentiStars(u16)` | 0–500 | 4.2 → `420` |
| Cantidad | `Quantity{num:i64, den:u32}` | racional exacto | 1½ → `{3,2}` |
| Temperatura | `DeciCelsius(i16)` | — | 180.0 °C → `1800` |
| Duración | `Seconds(u32)` | — | 90 s |
| Masa/volumen | `MilliUnit(i64)` | — | 250 g → `250000` |
| Epoch | `EpochSecs(i64)` / `EpochMs(i64)` | — | — |

**⚠️ Corrección a una propuesta anterior:** el rating 4.2 **no sobrevive** a
media estrella. Se usa `CentiStars(u16)` — dos enteros más de rango, cero
pérdida, y sigue pasando `canonical_strict`.

**`[D]` Esto no es una limitación: es una mejora.** Los racionales exactos
eliminan el error de redondeo en el escalado, y el umbral 0.70 se vuelve una
comparación entera exacta, no una comparación de floats.

---

## 7. FASES R0–R13 — ORDEN OBLIGATORIO

| Hito | Entrega | Criterio de aceptación | Verificación |
|---|---|---|---|
| **R0** | **Licencias** (`LICENSE-MIT`, `LICENSE-APACHE`) + `/docs` completo + workspace esqueleto + CI local | `license` deja de ser `None`; compila; sin secretos en el repo | `cargo check --workspace` |
| **R1** | `xtask arch` con las 7 reglas + `sazn-core` `no_std` vacío | el gate pasa; el core compila a wasm32 | `cargo run -p xtask -- arch` + build wasm |
| **R2** | **Cuantización**: `ConfidenceBp`, `Quantity`, `MicroUsd`, `CentiStars`, `DeciCelsius`, `MilliUnit` | ≥ 40 fixtures verdes; `canonical_strict` acepta un payload de prueba | `cargo test -p sazn-core` |
| **R3** | `sazn-core`: normalizador, escalado, unidades, detectores | ≥ 30 fixtures realistas (fracciones, rangos, «una pizca», mezcla métrico/imperial, es/ca/en) | `cargo test -p sazn-core` + `proptest` |
| **R4** | `sazn-kkg`: ontología ≥ 600 ingredientes + 14 alérgenos UE | cobertura de los 14 alérgenos; `canonical_id` resuelve o devuelve `None` | tests + revisión de fuente |
| **R5** | **`sazn-safety` EN SERVIDOR**: motor + Sanity + HCS diagnóstico + RTS | gambas→`Warning`; desconocido→`Unknown`; cobertura ≥ 90 % en líneas críticas | `cargo test -p sazn-safety` + `cargo llvm-cov` |
| **R6** | `sazn-server`: Axum + OIDC + sqlx + rate limit + SSRF + PolicyEngine + libro de créditos | batería de seguridad verde; migraciones aplicadas | tests de seguridad + Testcontainers |
| **R7** | Importación estructurada (JSON-LD → microdatos) **sin IA** | importa recetas con datos estructurados sin tocar el modelo | E2E import |
| **R8** | **`POST /v1/acp/receipt` en NexusZT** + `sazn-nexus` + `sazn-receipt` | el recibo se emite, se encadena y se verifica | test de contrato + `verify-bundle.sh` |
| **R9** | Capacidades IA `parse_recipe_from_{html,text}` + registry + guards + evals | golden set sin regresión; inyección bloqueada | `cargo test -p sazn-server --test evals` |
| **R10** | `sazn-web`: design system + shell + i18n + biblioteca + detalle + revisión | búsqueda sin tildes; escalado correcto; 3 temas; ARIA | Playwright + axe |
| **R11** | **Cook Mode web**: pasos, timers múltiples, wake lock, offline, sesión reanudable | 3 timers simultáneos en modo avión; sin interrupciones | E2E + prueba manual |
| **R12** | **Verificación offline en el cliente** + bundle para terceros | un tercero verifica sin el repo ni claves | `verify-bundle.sh` externo |
| **R13** | Endurecimiento: exportación, borrado de cuenta, rendimiento, a11y, auditoría WASM | todos los criterios de §10 marcados; WASM sin secretos | `audit-wasm.sh` + axe + Lighthouse |

**🔴 R5 es el trabajo grande.** Mover el motor de `app/src/main/` al servidor.
**R8 es el único endpoint nuevo que hay que construir en NexusZT.**

### 7.1 Fases posteriores (no construir hasta R13 aceptado)

| Fase | Contenido | Hito de negocio |
|---|---|---|
| **R14–R20** | Voz en Cook Mode (Live API, token efímero), TTS, Stripe + Plus | diferenciador manos libres |
| **R21–R28** | Foto/audio/vídeo, sustituciones, adaptación, nutrición con rango | más valor por crédito |
| **R29–R40** | Plan semanal, despensa, compra compartida, **capa social completa** (SOCIAL.md) | retención y Familia |
| **R41+** | Embeddings, creadores, marketplace, B2B | ingresos de marketplace |

---

## 8. MONETIZACIÓN COMO ARQUITECTURA

**Toda decisión económica se toma en el servidor. El cliente la refleja.**

### 8.1 El contrato de entitlement

```rust
// crates/sazn-proto/src/entitlements.rs
//! Lo que el servidor devuelve. El cliente lo muestra, no lo calcula.

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entitlements {
    pub plan: Plan,
    pub limits: Limits,
    pub usage: Usage,
    pub reset_at_epoch_s: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plan { Free, Plus, Family }

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Limits {
    pub imports_per_day: u32,
    pub voice_minutes_per_day: u32,
    pub family_members: u8,
    pub circles: u8,
    pub circle_households: u8,
    pub cookalongs_per_month: u8,
    pub heritage_recipes: u16,
    pub result_photos_per_month: u16,
}
```

**Reglas:**

1. El cliente **no contiene los valores de `limits`**. Los muestra tal cual.
2. El cliente **no concede Plus/Family por sí mismo**. Si el servidor devuelve
   `Free`, la UI muestra bloqueado con el motivo; nunca lo habilita localmente.
3. **La compra se verifica en servidor.** El cliente envía el token de Stripe;
   el servidor consulta la API de Stripe, comprueba que el token no se usó
   antes, y **solo entonces** actualiza el entitlement.
4. **Webhooks de Stripe** mantienen el estado sincronizado sin depender del
   cliente: renovación, gracia, cancelación, revocación.
5. **Al caducar:** el servidor sigue devolviendo acceso a lo guardado y
   exportación; solo reduce `limits`.

**Regla de oro:** si el WASM se modifica para «desbloquear» Plus, el servidor
sigue devolviendo `Free` y las capacidades siguen denegadas con
`ENTITLEMENT_REQUIRED`.

### 8.2 Libro de créditos: reserva → liquidación → reembolso

```sql
CREATE TABLE ai_credits_ledger (
    id              UUID PRIMARY KEY,
    uid             TEXT NOT NULL REFERENCES users(uid),
    kind            TEXT NOT NULL,        -- grant | reserve | consume | refund | expire
    amount          BIGINT NOT NULL,      -- enteros, RS-04
    capability      TEXT,
    cost_micro_usd  BIGINT,               -- MicroUsd, nunca NUMERIC con decimales
    idempotency_key TEXT UNIQUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX ON ai_credits_ledger (uid, created_at DESC);
```

**El ciclo:** reservar antes de llamar al modelo → liquidar con el coste real
→ reembolsar si falla. **El cliente nunca escribe en el libro.**

### 8.3 Lo que nunca se bloquea — RS-09 / RS-10

| Garantía | Test que la prueba |
|---|---|
| Exportar la biblioteca (JSON / Markdown / JSON-LD) en Free | `free_user_can_export_all` |
| Cocinar una receta guardada en Cook Mode, sin red | `cook_mode_works_offline_on_free` |
| Ver la evaluación de seguridad ya calculada | `free_user_sees_cached_verdict` |
| Eliminar la cuenta y todos los datos | `free_user_can_delete_account` |
| **La seguridad alimentaria básica, siempre** | `free_user_evaluates_safety_unlimited` |

### 8.3 Precios: viven en configuración de servidor

| Plan | Precio orientativo | Incluye |
|---|---|---|
| Free | 0 € | biblioteca ilimitada, Cook Mode completo, motor de seguridad, N importaciones/día, exportación total |
| Plus | ~4,99 €/mes · ~39,99 €/año | más créditos, foto/audio/vídeo, plan semanal, sustituciones, adaptación, nutrición |
| Familia | ~7,99 €/mes · ~59,99 €/año | hasta 6 miembros con sync, compra compartida, despensa compartida, plan compartido |
| Packs de créditos | puntuales | picos de uso |

**A validar con test de mercado. Viven en `sazn-server`, nunca en el cliente.**

### 8.4 🔴 Y una tensión del plan original que hay que resolver

**«Exportar lista de compra a Amazon Fresh (afiliación opt-in)»** choca con
**«cero publicidad»**. Resolución: la afiliación es **opt-in explícito por
exportación**, con el enlace marcado como afiliado, y **nunca** un botón por
defecto ni una recomendación patrocinada dentro de la IA. Se documenta en
`DECISIONS.md` y se implementa en R41+, no antes.

---

## 9. LOS SEIS ESTADOS DE UI — TODA PANTALLA LOS CUBRE

| Estado | Qué muestra |
|---|---|
| `cargando` | skeleton, nunca spinner sobre contenido |
| `vacío` | con una acción útil («Pega un enlace y verás tu primera receta verificada») |
| `contenido` | el caso normal |
| `error` | qué pasó + qué hacer + reintentar |
| `sin conexión` | **qué sigue funcionando** (Cook Mode, biblioteca, exportación) |
| `restringido por plan/cupo` | sin bloquear lo guardado; cuándo se reinicia |

Cada feature documenta en su `README.md` cómo resuelve los seis y qué clave
i18n usa.

---

## 10. CHECKLIST DE LANZAMIENTO

**Seguridad**
- [ ] Secretos fuera del repo y del WASM (`audit-wasm.sh` pasa)
- [ ] SSRF probado: IPv4/IPv6, redirecciones, DNS rebinding, `169.254.169.254`
- [ ] Rate limits activos por uid e IP
- [ ] `cargo deny check bans sources licenses` limpio
- [ ] `cargo run -p xtask -- arch` exit 0
- [ ] Token canario monitorizado
- [ ] Claves de firma en KMS/keyring, nunca en el repo

**Privacidad**
- [ ] Consentimientos versionados (`ConsentLog`)
- [ ] Pantalla «Qué datos usa la IA»
- [ ] Eliminación de cuenta accesible desde app **y desde web**
- [ ] Política de privacidad publicada; DPIA en `PRIVACY.md`
- [ ] **k-anonimato ≥ 50 antes de publicar cualquier tally** (RS-30)

**Calidad**
- [ ] R0–R13 aceptados
- [ ] Cobertura del motor de seguridad ≥ 90 % en líneas críticas
- [ ] Golden set sin regresión; ≥ 12 casos adversariales de inyección
- [ ] axe + navegación por teclado en los flujos críticos
- [ ] Prueba en un dispositivo de gama media real (navegador móvil)
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` exit 0
- [ ] Cook Mode: 3 timers en modo avión, sin interrupciones

**Atestado**
- [ ] `verify-bundle.sh` pasa **sin el repo y sin claves privadas**
- [ ] El bundle incluye recibo + prueba de inclusión + `tree_size`
- [ ] Un tercero llega al mismo veredicto con solo openssl + sha256sum + xxd

**Negocio**
- [ ] Planes y cupos en configuración de servidor
- [ ] Circuit breaker de coste probado
- [ ] Textos legales revisados
- [ ] Los cinco tests de «lo guardado nunca se bloquea» verdes

---

## 11. SIN VERIFICAR — DECLARADO ANTES DE EMPEZAR

```
□ Versiones de leptos, leptos_axum, leptos_router, sqlx, axum 0.8, rexie,
  openidconnect 4, governor 0.8, scraper 0.20, hickory-resolver 0.25:
  NO comprobadas. Verificar antes de `cargo add`. Regla: no inventar versiones.
□ ¿nexus-acp es consumible como dependencia externa? (crates.io / tag / path)
  Sin resolver esto, sazn-receipt no compila y el contrato compartido se cae.
□ POST /v1/acp/receipt: PROPUESTO. No existe en NexusZT.
□ El salt de household_ref y el umbral k≥50: diseño propuesto, sin calibrar.
□ Nadie ha dicho que pagaría por un atestado. 0 entrevistas.
```

---

**Fin de BLUEPRINT.md.** El código es el árbitro físico; `Cargo.toml` el de
versiones; este documento el de intención. Cualquier cambio en el motor de
seguridad, Cook Mode o redondeo culinario requiere doble revisión y entrada
en `docs/DECISIONS.md`.
````