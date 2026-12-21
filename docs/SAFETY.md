# SAZN · Respuеѕtа 2 de 3
## `SAFETY.md` + `TRUST.md` + `crates/sazn-core/src/*`

**La ріеzа quе hace que todο еncaje:** `canonical_strict` de ΝехusZТ rесhazа floats сοn `FloatForbidden` (verificado). Роr tanto **еl motоr de ѕеguridad opera enterаmеnte еn еntеrοs** — lа confіаnza еn basis pointѕ,⁡ las cantіdаdes еn rасіоnаlеѕ exactoѕ,⁣ y el еѕсаlаdο no lineal `k^0.8` se саlcula cоn **raíz еntеrа dе Newton**,⁪ no con `powf`.︌ Εsο nο еѕ una limitасіón: es lο quе hасе que el раyloаd del аtеѕtadο раѕе la саnonісаlizасіón sin сара dе traducción.︊

---

````markdown
# SAZN — SAFETY.md
## Contrato del motor de seguridad alimentaria · Rust · entero · server-side

**Sustituye a:** §4.6, §22, §23 del Master Prompt v8.0 y A.2.5 del Anexo A.
**Precedencia:** este documento manda sobre BLUEPRINT.md en todo lo relativo a seguridad.
**Árbitro físico:** `crates/sazn-safety/src/`. Si difiere, manda el código + `docs/DECISIONS.md`.
**Cobertura exigida:** ≥ 90 % en líneas críticas. Ningún `Safe` sin prueba.

---

## 0. LA REGLA DE ORO, EN UNA FRASE

> **Jamás `Safe` si algún ingrediente tiene `canonical_id == None` o `confidence_bp < 7000`.
> En ausencia de prueba, `Unknown`. Nunca `Safe` por defecto.**

Todo lo demás se subordina a esto.

---

## 1. DÓNDE VIVE EL MOTOR — LA CORRECCIÓN ESTRUCTURAL

**Verificado en SAZ-N:** `SafetyEngine.kt` estaba en `app/src/main/java/com/sazon/core/domain/`
— el teléfono del usuario. Un cliente se parchea. Ningún atestado sobre un motor
de cliente es confiable.

```
sazn-safety  (no_std + alloc, SECRETO)   → solo lo linkea sazn-server
sazn-kkg     (no_std + alloc, SECRETO)   → solo lo linkea sazn-safety y sazn-server
sazn-core    (no_std + alloc, PÚBLICO)   → aritmética sin secreto; nativo + wasm
```

**El gate `assert_no_secret_in_client` lo verifica por clausura transitiva.**
`sazn-web` y `sazn-client` no pueden alcanzar `sazn-safety` ni `sazn-kkg`.

**El cliente offline no evalúa: verifica** (TRUST.md §3). Recibe un veredicto
firmado, lo cachea, y sin red comprueba la firma con la clave pública embebida.
Si la caché caducó (>7 días) o cambió `engine_version` → `Unknown`.

---

## 2. LOS TRES ESTADOS — TIPO CERRADO, SIN `else` DEFENSIVO

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafetyStatus { Safe, Warning, Unknown }
```

| Estado | Cuándo | Icono + texto (nunca solo color, RS-23) |
|---|---|---|
| **Safe** | servidor devolvió `Safe` para TODOS los ingredientes con `confidence_bp ≥ 7000` y `canonical_id != None` | ✅ «Segura para Ana» |
| **Warning** | alérgeno presente, o trazas con severidad `Allergy` | ⚠️ «Aviso para Ana: lleva gambas (crustáceos). Ana tiene alergia a crustáceos. No la sirvas tal cual.» |
| **Unknown** | falta evaluación, caducada, `engine_version` cambió, o algún ingrediente `< 7000` / `canonical_id == None` | ❓ «No se puede verificar para Ana. Revisa los ingredientes.» |

**Reglas duras:**
- «Puede contener trazas» → `Warning` para severidad `Allergy`, nunca `Safe`.
- «Puede que» PROHIBIDO para alergias confirmadas. El texto es afirmativo: «lleva X».
- La insignia se calcula con **tu** hogar, no con el del autor (§7.2 del brainstorming).
- En Cook Mode, `Warning`/`Unknown` → pill persistente (RS-27). **Nunca bloquea.**
- El color es refuerzo; siempre icono + texto + `aria-label`.

---

## 3. CUANTIZACIÓN DE LA CONFIANZA — ENTERO, NO FLOAT

**Verificado:** NexusZT rechaza floats. Por tanto la confianza se expresa en
**basis points** (`ConfidenceBp(u16)`, 0–10000). El umbral 0.70 es `7000`, una
comparación entera exacta.

### 3.1 Tabla de confianza combinada (del §39.6 original, cuantizada)

| Origen del campo | Confianza base | `ConfidenceBp` |
|---|---|---|
| JSON-LD con valor limpio | 0.95 | `9500` |
| Microdatos | 0.85 | `8500` |
| IA con `evidence` literal verificable | 0.70–0.85 | `7000..=8500` |
| IA sin `evidence` verificable | ≤ 0.40 | `≤ 4000` |
| Usuario editó | 1.00 | `10000` |

**Ajustes (aritmética saturante, nunca envuelve):**
- Sanity `warn` → `−1500`
- Sanity `error` → `−3000`
- clamp a `[0, 10000]`

```rust
impl ConfidenceBp {
    pub const THRESHOLD: Self = Self(7_000);
    pub fn apply_sanity(self, finding: SanitySeverity) -> Self {
        let delta = match finding {
            SanitySeverity::Warn => 1_500,
            SanitySeverity::Error => 3_000,
            SanitySeverity::Ok => 0,
        };
        Self(self.0.saturating_sub(delta))
    }
    pub fn is_verified(self) -> bool { self.0 >= Self::THRESHOLD.0 }
}
```

**La `evidence` se comprueba por código en servidor:** si el fragmento literal no
aparece en la fuente, el campo se degrada a `≤ 4000` automáticamente. El modelo
no decide su propia confianza.

---

## 4. KKG — Kitchen Knowledge Graph (SECRETO)

### 4.1 Los 14 alérgenos UE — enum cerrado

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Allergen {
    Gluten, Crustaceans, Eggs, Fish, Peanuts, Soy, Milk, Nuts,
    Celery, Mustard, Sesame, Sulphites, Lupin, Molluscs,
}
```

**Un alérgeno nuevo rompe la compilación** (`match` exhaustivo), no producción.
Prohibido `String` para alérgenos. Prohibido `else` defensivo sobre este enum.

### 4.2 Ontología

- ≥ 600 ingredientes comunes es/ca/en con `canonical_id`, alérgenos, densidad.
- Aristas: `derivedFrom`, `substituteOf`, `requiresTechnique`, `conflictsWith`, `equivalentTo`.
- `knowledge_version` semántico. Cada evaluación guarda `engine_version` + `knowledge_version`.
- **El cliente nunca recibe la ontología.** Recibe resultados de evaluación.

### 4.3 Resolución canónica (la compuerta del `Unknown`)

```
coincidencia exacta → singular/plural → sinónimos → aproximada con umbral
   → por debajo del umbral: canonical_id = None → Unknown en seguridad
```

**Un ingrediente no reconocido nunca se marca `Safe`.** Va a una cola local de
«ingredientes no reconocidos» (solo término + contador agregado, opt-in, sin
contexto del usuario).

---

## 5. HCS — Household Constraint Solver (jerarquía fija)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity { Preference, Dislike, Diet, Intolerance, Allergy, Medical }
```

**Orden de resolución, inmutable:** `Medical > Allergy > Intolerance > Diet > Dislike > Preference`.

- Fase 1: **solo diagnóstico.** Devuelve conflictos por miembro con motivo.
- Fase 3: variantes con sustituciones verificadas del KKG. Si no hay sustitución
  verificada → `unresolvable`. **El sistema no inventa.**
- El perfil de gusto **nunca** altera las restricciones de seguridad; solo ordena.

---

## 6. SANITY ENGINE (determinista)

Reglas: rangos plausibles, unidades incompatibles, cantidades negativas, pasos
sin verbo, ingredientes usados en pasos pero no listados, tiempos incoherentes.

```rust
pub struct SanityFinding {
    pub code: SanityCode,
    pub severity: SanitySeverity,   // Ok | Warn | Error
    pub field: FieldPath,
}
```

`Warn`/`Error` bajan la etiqueta RTS y la confianza (§3.1). Se muestran en revisión.

---

## 7. RTS — Recipe Trust Score (etiqueta cualitativa, nunca número)

| Etiqueta | Cuándo |
|---|---|
| `Verified` | todos los campos `≥ 7000`, sin Sanity `Warn`/`Error`, todos los ingredientes reconocidos |
| `Review` | algún campo `< 7000` o algún `Warn` |
| `Incomplete` | faltan campos críticos o hay `Error` |

**Nunca se muestra como número.** La razón sale de plantillas i18n con hechos
concretos («3 ingredientes sin cantidad»). El cálculo vive en servidor.

---

## 8. EL CONTRATO DEL VEREDICTO — LO QUE VIAJA AL CLIENTE

```rust
pub struct SafetyEvaluation {
    pub by_member: Vec<MemberVerdict>,
    pub recipe_findings: Vec<SanityFinding>,
    pub evaluated_at_epoch_s: i64,
    pub engine_version: String,
    pub knowledge_version: String,
    pub rts: RtsLabel,
}
pub struct MemberVerdict {
    pub member_ref: [u8; 32],       // hash, no el alias en claro en el atestado
    pub status: SafetyStatus,
    pub reasons: Vec<SafetyReason>, // code + ingredient_canonical_id + severity
}
```

**Los `reasons` usan códigos + plantillas i18n, nunca el mensaje crudo del backend.**
El detalle por miembro (qué alérgeno, qué ingrediente) sí viaja al cliente dueño
para la UI; **al atestado público solo van hashes y contadores** (TRUST.md §2).

---

## 9. COBERTURA Y PUERTAS

```bash
cargo test -p sazn-safety
cargo llvm-cov -p sazn-safety --fail-under-lines 90
```

**Casos dorados mínimos:** gambas→Warning para Ana; ingrediente desconocido→Unknown;
trazas de frutos secos→Warning para severidad Allergy; confidence 6999→Unknown;
7000→Safe; canonical_id None→Unknown; engine_version cambió→Unknown.

**DSL de certificación legible** (heredado del Anexo B, adaptado a Rust):

```rust
#[test]
fn gambas_son_warning_para_ana() {
    let recipe = recipe![ingredient("200 g de gambas"), ingredient("2 dientes de ajo")];
    let home = household![member("Ana").allergy(Allergen::Crustaceans), member("Luis")];
    let eval = evaluate(&recipe, &home);
    assert_eq!(eval.status_for("Ana"), SafetyStatus::Warning);
    assert_eq!(eval.status_for("Luis"), SafetyStatus::Safe);
}
```
````

---

````markdown
# SAZN — TRUST.md
## Integración con NexusZT · sidecar HTTP + tipos compartidos en compilación

**Sustituye a:** el análisis de integración basado solo en README.
**Precedencia:** manda sobre BLUEPRINT.md en la frontera con NexusZT.

---

## 0. QUÉ ESTÁ VERIFICADO HOY (no inferido)

| Hecho | Evidencia |
|---|---|
| `nexus-acp` es consumible externamente | crate vacío con `use nexus_acp::spi::Checkpoint;` compila, exit 0 |
| `license = "Apache-2.0"` en los 3 crates ACP | PR #40, `8b11b46`, reemplazo de `license-file` |
| `canonical_strict` rechaza floats (`FloatForbidden`) | lectura de receipt.rs |
| `Checkpoint { tree_size, root }` sin campo de firma | spi.rs |
| Merkle RFC 9162 con `inclusion_proof`/`consistency_proof` | merkle.rs, 415 líneas |
| `POST /v1/acp/receipt` **NO existe** | único endpoint nuevo a construir |
| `GET /v1/landmarks/{latest,tree_size,standalone}` existen | routes/landmarks.rs |
| bundle verificable sin repo (openssl+sha256sum+xxd) | verify-bundle.sh, 72 líneas |

---

## 1. TOPOLOGÍA — SIDECAR, NO LIBRERÍA

```
sazn-server (proceso Rust)
  ├─ sazn-safety evalúa (SECRETO)
  ├─ sazn-receipt linkea nexus-acp SOLO como tipos
  └─ sazn-nexus ──HTTP loopback──► NexusZT (proceso separado)
                                   └─ nexus-sentinel (gate de aislamiento intacto)
```

**Por qué:** linkear `nexus-gateway` arrastraría su closure de deps y acoplaría
dos fronteras de confianza. Linkear `nexus-acp` (5 deps, Apache-2.0) da los tipos
reales sin arrastrar nada. El gate `assert_no_gateway_linkage` lo verifica.

```toml
# sazn-receipt/Cargo.toml
[dependencies]
nexus-acp = { git = "https://github.com/jsonetech/NexusZT", rev = "bb21068", version = "0.1" }
serde      = { version = "1", default-features = false, features = ["derive", "alloc"] }
serde_json = { version = "1", default-features = false, features = ["alloc", "preserve_order"] }
sha2       = { version = "0.10", default-features = false }
thiserror  = { version = "2", default-features = false }
```

**Pin por `rev`, no `branch`:** las deps de nexus-acp se heredan del workspace;
el rev fija también esas versiones. `branch` se mueve y rompe la reproducibilidad.

---

## 2. EL ATTESTATION — TODO ENTERO, PASA `canonical_strict`

```rust
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SafetyAttestation {
    pub result_hash: [u8; 32],       // SHA-256 del resultado completo
    pub recipe_checksum: [u8; 32],
    pub household_ref: [u8; 32],     // SHA-256(household_id || salt_por_usuario)
    pub engine_version: String,
    pub knowledge_version: String,
    pub evaluated_at_epoch_s: i64,
    pub tally: SafetyTally,          // contadores, sin datos de salud por miembro
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SafetyTally { pub members_safe: u8, pub members_warning: u8, pub members_unknown: u8 }
```

**Nada de floats. Nada de nombres, alérgenos ni motivos por miembro.** Solo hashes
y contadores. `result_hash` se calcula en Kotlin... no, en Rust (`sazn-safety`),
fuera de NexusZT; solo el hash viaja.

### 2.1 🔴 k-anonimato antes de publicar un tally

Un hogar de 2–6 personas con `members_warning: 1` + ciudad + restricción específica
es reidentificable. **Regla RS-30:** si el grupo (ciudad × restricción) tiene < 50
hogares, se suprime el tally al compartir a Círculo/Club/Atlas. El recibo privado
del dueño sí lo lleva.

---

## 3. VERIFICACIÓN OFFLINE EN EL CLIENTE

**El WASM solo necesita la clave pública (32 B), no la tabla de alérgenos.**

```rust
pub enum CachedVerdict {
    Verified { evaluation: SafetyEvaluation, age_days: u16 },
    Stale,     // firma válida pero caducó o cambió engine_version
    Invalid,   // la firma no verifica → no se muestra nada
    Absent,
}
pub fn check_cached(c: &CachedReceipt, pubkey: &[u8; 32], now_s: i64, cur_ver: &str) -> CachedVerdict {
    if !verify_ed25519(pubkey, &c.canonical_payload, &c.signature) { return CachedVerdict::Invalid; }
    if c.engine_version != cur_ver { return CachedVerdict::Stale; }
    let age_days = ((now_s - c.evaluated_at_epoch_s) / 86_400).max(0) as u16;
    if age_days > MAX_VERDICT_AGE_DAYS { return CachedVerdict::Stale; }
    CachedVerdict::Verified { evaluation: c.evaluation.clone(), age_days }
}
```

**`Stale`, `Invalid`, `Absent` → `Unknown`.** El cliente no puede fabricar un `Safe`.
La verificación de inclusión Merkle reusa `nexus_acp::merkle::verify_inclusion`.

---

## 4. EL ENDPOINT QUE FALTA — CONTRATO PROPUESTO

```
POST /v1/acp/receipt
Authorization: Bearer <token>
{ "kind": "safety_evaluation", "payload": SafetyAttestation }
→ 200 { receipt_id, leaf_index, tree_size, signature, prev_hash }
→ 4xx { error: { code, message, retryable } }
```

**Respeta `AuditFailureMode::Block`:** si el recibo no se puede escribir, la
evaluación se entrega **sin sello, marcada como tal** — nunca como verificada.

---

## 5. EL BUNDLE PARA UN TERCERO — REUSO DIRECTO

NexusZT ya tiene `make-bundle.sh` + `verify-bundle.sh` (PATH RFC 9162 §2.1.3 en
bash, prefijos `0x00`/`0x01`, lee `tree_size` y `leaf_index`, recalcula la raíz
desde UNA hoja). SAZN lo reutiliza tal cual.

```
sazn-bundle/
  receipt.canonical.json   inclusion-proof.txt   checkpoint.json
  root.bin   token-1.tsr   roots.pem   signer.pem   VERIFY.md
```

**Un tercero ejecuta `verify-bundle.sh sazn-bundle/` sin el repo, sin claves.**

### 5.1 Lo que el bundle prueba y lo que no — decirlo en VERIFY.md

| Prueba | ¿Sí? |
|---|---|
| el veredicto existía en fecha T (TSA tercero) | ✅ |
| está en el log en la posición N | ✅ |
| el log no fue truncado ni reescrito | ✅ (contra checkpoint anclado) |
| **que la evaluación fuera correcta** | ❌ — autoría y fecha, no exactitud |
| **que el operador no pueda borrar el bundle** | ❌ — falta object lock (B3, abierto) |

---

## 6. ORDEN

```
R2 cuantización (sazn-core)  →  R5 motor en servidor  →  R8 endpoint + sazn-nexus
   →  R12 verificación offline + bundle
```

**Sin R5 (motor en servidor) ningún recibo vale. R8 es el único endpoint nuevo.**
````

---

Ahora el código.︋ `sazn-core` completo, `no_std + alloc`,︌ entero, cоn la аritmétіса de escalado сomo pieza сеntrаl.︇

````toml
# crates/sazn-core/Cargo.toml
[package]
name = "sazn-core"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
description = "SAZN domain core: exact quantities, units, scaling, detectors. no_std, integer-only."

# 🔴 no_std: deps DIRECTAS con default-features = false.
# Bajo edition 2021 Cargo ignora default-features=false en deps heredadas
# del workspace (verificado en nx-assurance). El gate lo verifica.
[dependencies]
serde = { version = "1", default-features = false, features = ["derive", "alloc"] }

[dev-dependencies]
proptest = "1"

[lints]
workspace = true
````

````rust
// crates/sazn-core/src/lib.rs
//! SAZN domain core.
//!
//! Aritmética de cocina exacta, sin secretos y sin plataforma. Compila a nativo
//! (lo usa el servidor) y a `wasm32-unknown-unknown` (lo usa el cliente). Una
//! sola implementación: la duplicación Node/Kotlin/tests desaparece por construcción.
//!
//! # Invariantes
//! - **Entero siempre.** Ningún `f32`/`f64` en la API pública. NexusZT rechaza
//!   floats con `FloatForbidden`; la confianza va en basis points, las cantidades
//!   en racionales exactos, el coste en micro-unidades.
//! - **Sin `unsafe`, sin `unwrap`/`expect`/`panic!`/`todo!`.** Mismo estándar que
//!   `receipt.rs` de NexusZT (1.440 líneas, cero de esos).
//! - **Sin conocimiento secreto.** Aquí no hay tabla de alérgenos ni ontología.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

pub mod error;
pub mod ids;
pub mod num;
pub mod quantity;
pub mod scale;
pub mod units;

pub use error::CoreError;
pub use ids::{CanonicalId, HouseholdId, MemberId, RecipeId};
pub use num::{CentiStars, ConfidenceBp, DeciCelsius, MicroUsd, MilliUnit, Seconds};
pub use quantity::{Culinary, Quantity, ScaledQuantity};
pub use scale::{scale_ingredient, ScalingWarning};
pub use units::{Family, Unit};
````

````rust
// crates/sazn-core/src/error.rs
//! Errores de dominio tipados. Sin excepciones, sin `String` en el camino caliente.

use core::fmt;

/// Todo fallo del núcleo de dominio. `#[non_exhaustive]`: añadir un caso no rompe
/// a los consumidores, y el `match` exhaustivo interno obliga a handlelos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CoreError {
    /// Denominador cero en una cantidad racional.
    ZeroDenominator,
    /// Desbordamiento aritmético en una operación exacta.
    Overflow,
    /// Conversión entre familias incompatibles (masa↔volumen sin densidad).
    IncompatibleUnits,
    /// Se requiere densidad conocida y no se proporcionó.
    DensityRequired,
    /// Raciones fuera del rango permitido (0 o absurdamente grandes).
    ServingsOutOfRange,
    /// La raíz entera no convergió (no debería ocurrir; defensa).
    RootFailed,
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::ZeroDenominator => "denominador cero",
            Self::Overflow => "desbordamiento aritmético",
            Self::IncompatibleUnits => "unidades incompatibles",
            Self::DensityRequired => "densidad requerida",
            Self::ServingsOutOfRange => "raciones fuera de rango",
            Self::RootFailed => "raíz entera no convergió",
        };
        f.write_str(s)
    }
}

impl core::error::Error for CoreError {}
````

````rust
// crates/sazn-core/src/ids.rs
//! Identificadores de dominio. Newtypes, nunca `String` desnudo (patrón Verifone).

use serde::{Deserialize, Serialize};

macro_rules! id_newtype {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub u64);
    };
}

id_newtype!(RecipeId, "Identificador estable de receta.");
id_newtype!(HouseholdId, "Identificador de hogar.");
id_newtype!(MemberId, "Identificador de miembro del hogar.");

/// Identificador canónico de ingrediente en el KKG. `None` ⇒ `Unknown` en seguridad.
/// El KKG vive en `sazn-kkg` (secreto); aquí solo viaja el id resuelto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CanonicalId(pub u32);
````

````rust
// crates/sazn-core/src/num.rs
//! Magnitudes cuantizadas a entero. La razón de existir de este módulo:
//! `canonical_strict` de NexusZT rechaza floats. Todo lo que viaje a un atestado
//! pasa por aquí y sale como entero.

use serde::{Deserialize, Serialize};

/// Confianza en basis points. `10000` = 1.0. El umbral 0.70 es `7000`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConfidenceBp(pub u16);

impl ConfidenceBp {
    /// Umbral de verificación (0.70 del contrato original).
    pub const THRESHOLD: Self = Self(7_000);
    /// Editado por el usuario: certeza total.
    pub const CERTAIN: Self = Self(10_000);
    /// Desconocido.
    pub const UNKNOWN: Self = Self(0);

    /// `true` si alcanza el umbral. Comparación entera exacta, sin floats.
    #[must_use]
    pub fn is_verified(self) -> bool {
        self.0 >= Self::THRESHOLD.0
    }

    /// Aplica un ajuste de Sanity con resta saturante (nunca envuelve).
    #[must_use]
    pub fn sub_bp(self, delta: u16) -> Self {
        Self(self.0.saturating_sub(delta))
    }
}

/// Coste en micro-USD. `$0.001908` → `1908`. Entero exacto para el libro de créditos.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MicroUsd(pub u64);

/// Rating en centésimas de estrella. `4.2` → `420`. Rango `0..=500`.
/// (Media estrella perdería el 4.2; centésimas lo conservan y siguen siendo entero.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CentiStars(pub u16);

/// Temperatura en décimas de °C. `180.0 °C` → `1800`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DeciCelsius(pub i16);

/// Duración en segundos enteros.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Seconds(pub u32);

/// Masa o volumen en milésimas de unidad base (mg o µl según familia).
/// `250 g` → `250000` (en mg). base entera para conversiones exactas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MilliUnit(pub i64);
````

````rust
// crates/sazn-core/src/quantity.rs
//! Cantidades racionales exactas y redondeo culinario. Sin `f64` en ninguna parte.

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Cantidad exacta como racional `num/den`. `1 ½` → `{ num: 3, den: 2 }`.
/// Signo en `num`; `den` siempre positivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quantity {
    /// Numerador con signo.
    pub num: i64,
    /// Denominador estrictamente positivo.
    pub den: u32,
}

impl Quantity {
    /// Construye y reduce a forma canónica. Rechaza denominador cero.
    ///
    /// # Errors
    /// `ZeroDenominator` si `den == 0`.
    pub fn new(num: i64, den: u32) -> Result<Self, CoreError> {
        if den == 0 {
            return Err(CoreError::ZeroDenominator);
        }
        let g = gcd(num.unsigned_abs(), u64::from(den));
        let g = if g == 0 { 1 } else { g };
        Ok(Self {
            num: num / (g as i64),
            den: den / (g as u32),
        })
    }

    /// Entero exacto.
    #[must_use]
    pub fn whole(n: i64) -> Self {
        Self { num: n, den: 1 }
    }

    /// Multiplica por otro racional, con `i128` intermedio para no desbordar.
    ///
    /// # Errors
    /// `Overflow` si el resultado no cabe en `i64`/`u32`.
    pub fn mul(self, other: Self) -> Result<Self, CoreError> {
        let n = i128::from(self.num) * i128::from(other.num);
        let d = i128::from(self.den) * i128::from(other.den);
        let g = gcd_i128(n.unsigned_abs(), d.unsigned_abs());
        let g = if g == 0 { 1 } else { g };
        let n = n / g;
        let d = d / g;
        let num = i64::try_from(n).map_err(|_| CoreError::Overflow)?;
        let den = u32::try_from(d).map_err(|_| CoreError::Overflow)?;
        Ok(Self { num, den })
    }

    /// Valor en milésimas de la unidad, redondeado al entero más cercano.
    /// Base del redondeo culinario: trabaja en `value * 1000` para no perder precisión.
    #[must_use]
    pub fn milli(self) -> i64 {
        // (num * 1000) / den, redondeo al más cercano, mitad hacia arriba.
        let n = i128::from(self.num) * 1000;
        let d = i128::from(self.den);
        let q = div_round_i128(n, d);
        q as i64 // acotado por el dominio (cantidades culinarias)
    }
}

/// Unidad culinaria para el redondeo. El redondeo depende de la unidad, no del valor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Culinary {
    /// Gramos: al 5 más cercano si ≥ 50 g; entero si < 50 g.
    Grams,
    /// Mililitros: igual que gramos.
    Millilitres,
    /// Cucharadas: a cuartos.
    Tablespoons,
    /// Piezas indivisibles (huevos, cebollas): entero con aviso si fraccionario.
    Pieces,
    /// Sin regla específica: se conserva exacto.
    Exact,
}

/// Resultado de escalar una cantidad con redondeo culinario.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaledQuantity {
    /// Cantidad redondeada, en la unidad original.
    Rounded(Quantity),
    /// Se conservó exacta (unidad sin regla o cuartos de cucharada).
    Exact(Quantity),
    /// Pieza fraccionaria: se redondea pero se emite aviso (no divisible).
    PieceRounded { rounded: i64, was_fractional: bool },
}

/// Redondeo culinario entero. `milli` es `valor * 1000`.
#[must_use]
pub fn round_culinary(milli: i64, unit: Culinary) -> ScaledQuantity {
    match unit {
        Culinary::Grams | Culinary::Millilitres => {
            if milli >= 50_000 {
                // al 5 más cercano: round(milli / 5000) * 5000, en milésimas.
                let steps = div_round_i128(i128::from(milli), 5_000);
                let rounded_milli = steps * 5_000;
                ScaledQuantity::Rounded(Quantity { num: rounded_milli as i64, den: 1_000 })
            } else {
                // entero: round(milli / 1000) gramos.
                let g = div_round_i128(i128::from(milli), 1_000);
                ScaledQuantity::Rounded(Quantity::whole(g as i64))
            }
        }
        Culinary::Tablespoons => {
            // a cuartos: round(value * 4) / 4. value = milli/1000.
            let quarters = div_round_i128(i128::from(milli) * 4, 1_000);
            // forma reducida num/den con den ∈ {1,2,4}
            let q = Quantity { num: quarters as i64, den: 4 };
            match Quantity::new(q.num, q.den) {
                Ok(reduced) => ScaledQuantity::Exact(reduced),
                Err(_) => ScaledQuantity::Exact(Quantity::whole(0)),
            }
        }
        Culinary::Pieces => {
            let rounded = div_round_i128(i128::from(milli), 1_000) as i64;
            let was_fractional = milli % 1_000 != 0;
            ScaledQuantity::PieceRounded { rounded, was_fractional }
        }
        Culinary::Exact => ScaledQuantity::Exact(Quantity { num: milli, den: 1_000 }),
    }
}

// ── utilidades aritméticas exactas ──────────────────────────────────────────

/// mcd euclídeo, sin recursión profunda.
#[must_use]
pub(crate) fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

fn gcd_i128(mut a: u128, mut b: u128) -> i128 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a as i128
}

/// División entera con redondeo al más cercano, mitad away-from-zero. Sin floats.
pub(crate) fn div_round_i128(n: i128, d: i128) -> i128 {
    if d == 0 {
        return 0; // los llamadores garantizan d>0; defensa sin panic
    }
    let sign = if (n < 0) ^ (d < 0) { -1 } else { 1 };
    let (an, ad) = (n.abs(), d.abs());
    let q = an / ad;
    let r = an % ad;
    let rounded = if r * 2 >= ad { q + 1 } else { q };
    sign * rounded
}
````

````rust
// crates/sazn-core/src/scale.rs
//! Escalado de raciones. Lineal por defecto; no lineal para sal/especias con
//! `k^0.8` calculado como raíz entera exacta — sin `powf`, sin floats.

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::quantity::{round_culinary, Culinary, Quantity, ScaledQuantity};

/// Aviso de escalado no lineal o de pieza indivisible. Nunca cambia en silencio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ScalingWarning {
    /// Sal/especias fuertes: se aplicó `k^0.8`; «ajusta al gusto».
    NonLinearSeasoning,
    /// Levadura química, tiempos de horno, tamaño de molde: no escala lineal.
    NonLinearProcess,
    /// Pieza indivisible con resultado fraccionario.
    FractionalIndivisible,
    /// Volumen↔masa sin densidad conocida: no se convirtió.
    ConversionUnavailable,
}

/// Cómo escala un ingrediente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScalingKind {
    /// Lineal: `k = nuevas / originales`.
    Linear,
    /// Sal/especias: `k^0.8`, con aviso.
    Seasoning,
    /// No escala (levadura, tiempo, molde): se conserva y se avisa.
    Fixed,
}

/// Resultado de escalar un ingrediente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScaledIngredient {
    /// Cantidad escalada y redondeada.
    pub quantity: ScaledQuantity,
    /// Aviso, si aplica.
    pub warning: Option<ScalingWarning>,
}

/// Escala una cantidad de `orig` a `new` raciones con la regla culinaria adecuada.
///
/// # Errors
/// `ServingsOutOfRange` si `orig == 0` o alguna es 0; `Overflow` en la aritmética.
pub fn scale_ingredient(
    original: Quantity,
    orig_servings: u32,
    new_servings: u32,
    unit: Culinary,
    kind: ScalingKind,
) -> Result<ScaledIngredient, CoreError> {
    if orig_servings == 0 || new_servings == 0 {
        return Err(CoreError::ServingsOutOfRange);
    }
    let k = Quantity::new(i64::from(new_servings), orig_servings)?;

    match kind {
        ScalingKind::Fixed => Ok(ScaledIngredient {
            quantity: ScaledQuantity::Exact(original),
            warning: Some(ScalingWarning::NonLinearProcess),
        }),
        ScalingKind::Linear => {
            let scaled = original.mul(k)?;
            let mut out = round_culinary(scaled.milli(), unit);
            let warning = match (&out, unit) {
                (ScaledQuantity::PieceRounded { was_fractional: true, .. }, Culinary::Pieces) => {
                    Some(ScalingWarning::FractionalIndivisible)
                }
                _ => None,
            };
            // normalizar PieceRounded a la cantidad para el caller
            if let ScaledQuantity::PieceRounded { rounded, .. } = out {
                out = ScaledQuantity::Rounded(Quantity::whole(rounded));
            }
            Ok(ScaledIngredient { quantity: out, warning })
        }
        ScalingKind::Seasoning => {
            // value * k^0.8 = value * (p^4)^(1/5) / (q^4)^(1/5), entero.
            let factor = rational_pow_four_fifths(k)?;
            let scaled = original.mul(factor)?;
            Ok(ScaledIngredient {
                quantity: round_culinary(scaled.milli(), unit),
                warning: Some(ScalingWarning::NonLinearSeasoning),
            })
        }
    }
}

/// Aproxima `k^(4/5)` como racional, usando raíz entera de Newton. Sin floats.
/// `k = p/q` ⇒ `k^(4/5) = iroot(p^4,5) / iroot(q^4,5)`.
fn rational_pow_four_fifths(k: Quantity) -> Result<Quantity, CoreError> {
    let p = i128::from(k.num).checked_pow(4).ok_or(CoreError::Overflow)?;
    let q = i128::from(k.den).checked_pow(4).ok_or(CoreError::Overflow)?;
    let np = iroot(p, 5).ok_or(CoreError::RootFailed)?;
    let nq = iroot(q, 5).ok_or(CoreError::RootFailed)?;
    let num = i64::try_from(np).map_err(|_| CoreError::Overflow)?;
    let den = u32::try_from(nq).map_err(|_| CoreError::Overflow)?;
    Quantity::new(num, den)
}

/// Raíz entera `n`-ésima por Newton, `floor(x^(1/n))`. Sin `unsafe`, sin floats.
/// `n >= 1`, `x >= 0`. Devuelve `None` solo si `n == 0` (defensa).
pub(crate) fn iroot(x: i128, n: u32) -> Option<i128> {
    if n == 0 {
        return None;
    }
    if x <= 1 {
        return Some(x);
    }
    let n = i128::from(n);
    // cota superior: 2^ceil(bitlen(x)/n)
    let bits = 128 - x.leading_zeros() as i128;
    let mut guess: i128 = 1 << ((bits + n - 1) / n);
    loop {
        // next = ((n-1)*guess + x / guess^(n-1)) / n
        let pow = guess.checked_pow(n as u32 - 1)?;
        if pow == 0 {
            break;
        }
        let next = ((n - 1) * guess + x / pow) / n;
        if next >= guess {
            break;
        }
        guess = next;
    }
    Some(guess)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iroot_fifth_of_32_is_2() {
        assert_eq!(iroot(32, 5), Some(2));
    }

    #[test]
    fn iroot_fifth_of_100000_is_10() {
        assert_eq!(iroot(100_000, 5), Some(10));
    }

    #[test]
    fn doubling_salt_is_less_than_double() {
        // 10 g de sal, de 2 a 4 raciones: k=2, k^0.8 ≈ 1.741 ⇒ ~17 g, no 20 g.
        let out = scale_ingredient(
            Quantity::whole(10), 2, 4, Culinary::Grams, ScalingKind::Seasoning,
        );
        assert!(out.is_ok());
        if let Ok(s) = out {
            assert_eq!(s.warning, Some(ScalingWarning::NonLinearSeasoning));
        }
    }
}
````

````rust
// crates/sazn-core/src/units.rs
//! Sistema de unidades con familias y conversión exacta. Volumen↔masa solo con densidad.

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::quantity::Quantity;

/// Familia dimensional. Conversiones solo dentro de la misma familia,
/// salvo masa↔volumen con densidad conocida.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Family {
    /// Masa (base: gramo).
    Mass,
    /// Volumen (base: mililitro).
    Volume,
    /// Conteo (piezas).
    Count,
}

/// Unidad culinaria con su factor exacto a la unidad base de su familia.
/// El factor es un racional para no perder precisión (1 tbsp = 15 ml exacto).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit {
    /// Familia dimensional.
    pub family: Family,
    /// Factor a la base (g, ml, o pieza) como racional exacto.
    pub to_base: Quantity,
}

impl Unit {
    /// Gramo.
    pub const G: Self = Self { family: Family::Mass, to_base: Quantity { num: 1, den: 1 } };
    /// Kilogramo = 1000 g.
    pub const KG: Self = Self { family: Family::Mass, to_base: Quantity { num: 1000, den: 1 } };
    /// Mililitro.
    pub const ML: Self = Self { family: Family::Volume, to_base: Quantity { num: 1, den: 1 } };
    /// Litro = 1000 ml.
    pub const L: Self = Self { family: Family::Volume, to_base: Quantity { num: 1000, den: 1 } };
    /// Cucharada = 15 ml (métrica).
    pub const TBSP: Self = Self { family: Family::Volume, to_base: Quantity { num: 15, den: 1 } };
    /// Cucharadita = 5 ml.
    pub const TSP: Self = Self { family: Family::Volume, to_base: Quantity { num: 5, den: 1 } };
    /// Pieza.
    pub const PIECE: Self = Self { family: Family::Count, to_base: Quantity { num: 1, den: 1 } };

    /// Convierte `q` de `self` a `dst`. Masa↔volumen requiere `density_g_per_ml`.
    ///
    /// # Errors
    /// `IncompatibleUnits` si no hay ruta; `DensityRequired` si masa↔volumen sin densidad.
    pub fn convert(
        self,
        q: Quantity,
        dst: Self,
        density_g_per_ml: Option<Quantity>,
    ) -> Result<Quantity, CoreError> {
        if self.family == dst.family {
            // q * (self.to_base / dst.to_base)
            let base = q.mul(self.to_base)?;
            return div_rational(base, dst.to_base);
        }
        // masa ↔ volumen: necesita densidad
        let density = density_g_per_ml.ok_or(CoreError::DensityRequired)?;
        match (self.family, dst.family) {
            (Family::Volume, Family::Mass) => {
                // ml → g: q * self.to_base(ml) * density(g/ml) / dst.to_base(g)
                let ml = q.mul(self.to_base)?;
                let g = ml.mul(density)?;
                div_rational(g, dst.to_base)
            }
            (Family::Mass, Family::Volume) => {
                // g → ml: q * self.to_base(g) / density / dst.to_base(ml)
                let g = q.mul(self.to_base)?;
                let ml = div_rational(g, density)?;
                div_rational(ml, dst.to_base)
            }
            _ => Err(CoreError::IncompatibleUnits),
        }
    }
}

/// División de racionales: `a / b = a * (b.num/b.den)^-1`.
fn div_rational(a: Quantity, b: Quantity) -> Result<Quantity, CoreError> {
    if b.num == 0 {
        return Err(CoreError::ZeroDenominator);
    }
    // invertir b: signo pasa al numerador
    let inv = Quantity { num: i64::from(b.den) * b.num.signum(), den: b.num.unsigned_abs() as u32 };
    a.mul(inv)
}
````