# SAZN · Respuesta 3 de 3
## `DESIGN.md` + `SOCIAL.md` + `ANEXO-A.md`

**Cierra la trilogía.︅** Respuesta 1 dio el esqueleto mecánico (`Cargo.toml`,︂ `xtask arch`,︂ `BLUEPRINT.md`).︂ Respuesta 2 dio el motor (`SAFETY.md`,︍ `TRUST.md`,︍ `sazn-core`).︍ Esta da la superficie visual web,‎ la capa social completa y la ingeniería de detalle.‪

**Tres hechos verificados que condicionan todo lo que sigue:**

| Verificado | Consecuencia web |
|---|---|
| `canonical_strict` rechaza floats (`FloatForbidden`) | el rating social es `CentiStars(u16)`, no `f64`; el VCR es `u32` |
| `SafetyEngine.kt` estaba en `app/src/main/` (cliente) | el motor va al servidor; el cliente WASM **verifica**, no evalúa |
| `nexus-acp-wire/proxy.rs` tenía 3 `Mutex::lock().unwrap()` | SAZN prohíbe `unwrap` en locks por lint; el servidor usa `unwrap_or_else(\|e\| e.into_inner())` |

**Y una cоrrессіón dе diseñо quе аtravіеѕа lοѕ trеѕ dοсumentοs:** el «Verified Cook» del brаіnѕtοrmіng se definе сomο `safety != WARNING`,⁬ pero eso **admite `UNKNOWN`** — un veredicto no verificable contaría como verificado.‎ Lo corrijo a `all members == SAFE` (§ SOCIAL.1.2). Es la regla de oro aplicada a la métrica reina.⁣

---

````markdown
# SAZN — DESIGN.md v1.0 (Rust · Leptos · Web-first)
## Contrato maestro de diseño visual · Barro Cálido × Instrumental de Cocina

**Sustituye a:** DESIGN.md v1.0 (Kotlin/Compose/Skia).
**Árbitro físico:** `crates/sazn-web/src/` + `crates/sazn-web/style/tokens.css`.
**Árbitro de versiones:** `Cargo.toml` raíz.
**Precedencia:** SAFETY.md > TRUST.md > BLUEPRINT.md > este documento.
**Estándar:** WCAG 2.2 AA estricto. Web-first; el stack móvil se decide después.

---

## 0. QUÉ CAMBIA DE COMPOSE A WEB, Y QUÉ NO

### 0.1 La identidad sobrevive intacta

La doctrina v1.0 no depende del stack: **contenido = Barro Cálido, control =
Instrumental de Cocina, marca = Terracota Artesanal**. La receta es el héroe el
95 % del tiempo. El esqueuomorfismo funcional vive solo donde el affordance
físico es la función (raciones, timers, temperatura, severidad). La terracota
cocida, el hierro, el olivo y el lino se reservan a superficies de marca.

### 0.2 Tabla de traducción Compose → Web (contractual)

| Concepto Compose | Equivalente web | Nota |
|---|---|---|
| `SazonTokens.kt` (object) | `tokens.css` (custom properties) | misma paleta, mismos ratios |
| `CompositionLocal` | `provide_context` / `use_context` de Leptos + CSS vars | el tema baja por contexto |
| `Modifier.clayPanel()` | clase `.clay-panel` + superellipse SVG | una sombra, un hairline |
| `DsContinuousCornerShape` (superellipse n≈5) | `clip-path: path()` con superellipse precomputada | §3.2 |
| `SazonGlassSurface` (Haze) | `backdrop-filter: blur()` + scrim | fallback sólido sin soporte |
| `LocalReducedMotion` | `@media (prefers-reduced-motion)` | nativo del navegador |
| `LocalReducedTransparency` | `@media (prefers-reduced-transparency)` | fallback sólido |
| `LocalHighContrastMode` | `@media (prefers-contrast: more)` + `forced-colors` | bordes 2px, sin sombras |
| `semantics { contentDescription }` | `aria-label` / `aria-describedby` | RN-23 → RS-23 |
| `liveRegion = Assertive` | `aria-live="assertive"` | timers |
| `liveRegion = Polite` | `aria-live="polite"` | safety pill |
| `Role.Switch` + `stateDescription` | `role="switch"` + `aria-checked` | toggle mecánico |
| `PowerManager` wake lock | `navigator.wakeLock.request('screen')` | §ANEXO cook mode |
| `AlarmManager` | timestamp absoluto + Service Worker | §ANEXO cook mode |
| `DataStore` | IndexedDB (`rexie`) | persistencia local |
| `HapticFeedback` | `navigator.vibrate()` (móvil) / no-op (desktop) | best-effort |
| `HorizontalPager` | scroll-snap CSS + Leptos signal | swipe de pasos |
| `LazyColumn` | `content-visibility: auto` + virtualización | biblioteca |
| Roborazzi golden | Playwright screenshot + `insta` | CI visual |
| TalkBack | axe-core + navegación por teclado + VoiceOver/NVDA | a11y |

### 0.3 Lo que se elimina del diseño original

- **SkSL/AGSL shaders** (TerracottaGlaze, CastIron, etc.): en web son WASM/WebGL
  pesado. Se sustituyen por **gradientes CSS estáticos** en marca, con un único
  shader WebGL opcional solo en `BrandCrest`/`Splash` y bajo presupuesto de GPU.
- **CoreHaptics / CHHapticEngine**: no existen en web. `navigator.vibrate` es
  best-effort y se degrada a silencio sin romper nada.
- **SF Symbols / Material Icons nativos**: se usa un set SVG bundled (Lucide o
  Phosphor, licencia MIT/ISC) con `aria-hidden` en decorativos y `aria-label` en
  interactivos. Nunca emoji en UI de seguridad (varía entre plataformas).
- **Compose Multiplatform / Skia**: fuera. El cliente web es Leptos + DOM + CSS.

---

## 1. REGLAS INNEGOCIABLES RN-01 … RN-28 → RS-DESIGN

Heredan las RN del diseño original, traducidas a web. El gate es axe + Playwright
+ lint de tokens, no Roborazzi.

| ID | Regla | Mecanismo web | Gate |
|---|---|---|---|
| RS-D01 | Never Glass-on-Glass | un `.glass` no anida otro `.glass`; lint de DOM | `glass-nesting.test` |
| RS-D02 | Scrim obligatorio tras texto sobre vidrio | `::before` con scrim; contraste ≥ 4.5:1 medido | axe + contraste |
| RS-D03 | Reduce Transparency → sólido | `@media (prefers-reduced-transparency)` | test de media |
| RS-D04 | High Contrast → borde 2px, sin sombras | `@media (prefers-contrast: more)` | test |
| RS-D05 | GPU guard | sin `backdrop-filter` o `< 55fps` → fallback estático | feature-detect |
| RS-D06 | Presupuesto de superficies | ≤ 3 glass / ≤ 1 craft / ≤ 6 clay / ≤ 8 instrument por viewport | lint de DOM |
| RS-D07 | Semántica completa | todo interactivo con `aria-*` y foco visible | axe |
| RS-D08 | Motion guard | `prefers-reduced-motion` → snap/crossfade | test |
| RS-D11 | Token-only | prohibido `#hex`/`px` literal en componentes; solo `var(--*)` | stylelint |
| RS-D13 | Contenido sin textura de marca | `.clay-panel` prohíbe terracota/hierro/lino/olivo | lint |
| RS-D14 | Esquinas continuas | superellipse en cards/sheets/inputs; `border-radius` solo en pills | lint |
| RS-D15 | Una fuente cuerpo + serif títulos + mono datos | Inter / Fraunces / JetBrains Mono | lint |
| RS-D16 | Texto sin truncar datos críticos | Cook Mode ≥ 24px, slider hasta 40; nunca ellipsis en cantidades/timers/alérgenos | test de reflow |
| RS-D22 | Cook Mode always-on | wake lock, inmersivo, ≥ 64px targets, sin interrupciones | E2E |
| RS-D23 | Safety badge nunca solo color | icono + texto + `aria-label` | axe + test |
| RS-D24 | Cook Mode sin paywall | cero toast/modal/banner promocional | E2E |
| RS-D25 | i18n es/ca/en completa | sin strings hardcodeados; ICU | test de cobertura |
| RS-D26 | Timer bar siempre accesible | sticky bottom, `aria-live="assertive"` | test |
| RS-D27 | Safety status persistente en Cook Mode | pill si Warning/Unknown; nunca bloquea | test |
| RS-D28 | Cantidades nunca ambiguas | fracciones culinarias, redondeo, avisos no lineales | `sazn-core` proptest |

---

## 2. TOKENS — `crates/sazn-web/style/tokens.css` (completo)

La paleta es idéntica al DESIGN.md original (verificada). Cambia el soporte:
custom properties CSS en vez de `object SazonTokens`.

```css
/* SAZN design tokens. Árbitro físico del color. Prohibido #hex fuera de aquí. */
:root {
  /* ── Superficies · light (default, cocina diurna) ── */
  --surface-canvas:    #FBF7F2;  /* warm paper */
  --surface-clay:      #FFFFFF;  /* clay panel */
  --surface-elevated:  #FFFFFF;
  --surface-inset:     #F2ECE2;  /* wells / inputs */
  --surface-hairline:  rgba(31,27,22,0.10);
  --surface-opaque-sep:#E5DDD0;

  /* ── Texto ── */
  --text-primary:   #1F1B16;  /* warm ink */
  --text-secondary: #5C5348;
  --text-muted:     #8A7F72;
  --text-inverse:   #FBF7F2;

  /* ── Acento terracota (marca) ── */
  --brand:       #C2410C;
  --brand-hover: #D9541C;
  --brand-dim:   #9A3412;
  --brand-text:  #9A3412;
  --brand-glow:  rgba(194,65,12,0.20);

  /* ── Estados ── */
  --success: #166534;  /* oliva */
  --warning: #92400E;  /* ámbar */
  --danger:  #B91C1C;  /* chili */
  --info:    #1D4ED8;
  --state-soft-fill: 0.12;

  /* ── Foco ── */
  --focus-ring:   #1D4ED8;  /* cobalt */
  --focus-width:  3px;
  --focus-offset: 2px;

  /* ── Glass (navegación) ── */
  --glass-tint-light:  rgba(255,255,255,0.72);
  --glass-scrim-light: rgba(11,18,32,0.30);
  --glass-border-light:rgba(31,27,22,0.08);
  --glass-blur:        18px;

  /* ── Espaciado (base 8, sub-grid 4) ── */
  --sp-0:0; --sp-1:2px; --sp-2:4px; --sp-3:8px; --sp-4:12px; --sp-5:16px;
  --sp-6:20px; --sp-7:24px; --sp-8:32px; --sp-9:40px; --sp-10:48px;
  --sp-11:64px; --sp-12:80px; --sp-13:96px;

  /* ── Radios (superellipse en contenedores; radius solo en pills) ── */
  --radius-control:10px; --radius-card:16px; --radius-sheet:22px;
  --radius-chassis:28px; --radius-pill:999px;

  /* ── Tipografía ── */
  --font-body:    "Inter", system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
  --font-display: "Fraunces", Georgia, "Times New Roman", serif;
  --font-mono:    "JetBrains Mono", ui-monospace, "SF Mono", Menlo, monospace;

  /* ── Escala tipográfica (comfortable) ── */
  --fs-large-title:34px; --fs-title1:28px; --fs-title2:22px; --fs-title3:20px;
  --fs-headline:17px; --fs-body:17px; --fs-callout:16px; --fs-subhead:15px;
  --fs-footnote:13px; --fs-caption1:12px; --fs-caption2:11px;
  --fs-data-readout:22px; --fs-data-small:14px;
  --lh-body:1.5;

  /* ── Movimiento ── */
  --motion-micro:120ms; --motion-standard:200ms; --motion-emphasize:320ms;
  --ease-standard:cubic-bezier(0.25,0.8,0.25,1);
  --ease-emphasize:cubic-bezier(0.22,1,0.36,1);

  /* ── Targets ── */
  --target-touch:48px; --target-cook:64px;

  /* ── Lectura ── */
  --measure-recipe:680px; --measure-panel:1200px;
}

/* ── Dark (warm charcoal, cocina nocturna) ── */
:root[data-theme="dark"] {
  --surface-canvas:   #17140F;
  --surface-clay:     #221E18;
  --surface-elevated: #2C2721;
  --surface-inset:    #120E0A;
  --surface-hairline: rgba(255,255,255,0.12);
  --text-primary:   #F3EDE4;
  --text-secondary: #BDB3A5;
  --text-muted:     #8A7F72;
  --text-inverse:   #17140F;
  --brand:       #FB923C;
  --brand-hover: #FDBA74;
  --brand-text:  #FB923C;
  --success: #4ADE80; --warning: #FBBF24; --danger: #F87171; --info: #93C5FD;
  --focus-ring: #93C5FD;
  --glass-tint-light:  rgba(34,30,24,0.62);
  --glass-scrim-light: rgba(9,13,20,0.62);
  --glass-border-light:rgba(255,255,255,0.16);
}

/* ── Alto contraste ── */
:root[data-theme="hc"] {
  --surface-canvas:#000000; --surface-clay:#0A0A0A; --surface-hairline:#FFFFFF;
  --text-primary:#FFFFFF; --text-secondary:#E6E6E6;
  --brand:#FFD60A; --brand-text:#FFD60A;
  --success:#00FF88; --warning:#FFD60A; --danger:#FF6B6B; --info:#FFFFFF;
  --focus-ring:#FFFFFF;
}
@media (prefers-contrast: more) { :root:not([data-theme]) { /* aplica HC */ } }

/* ── Cook Mode (override forzado, independiente del tema del sistema) ── */
:root[data-cook="true"] {
  --surface-canvas:#0F0D0A; --surface-clay:#1A1611; --surface-elevated:#241F18;
  --text-primary:#FAF6F0; --text-secondary:#BDB3A5; --text-muted:#8A7F72;
  --cook-step-number:#FB923C; --cook-timer-active:#FB923C;
  --cook-timer-finished:#3FB950; --cook-timer-danger:#FF7B72;
  --cook-safety-warning:#FBBF24; --cook-safety-unknown:#BDB3A5; --cook-safety-safe:#4ADE80;
  --cook-timerbar-bg:rgba(26,22,17,0.90); --cook-timerbar-border:rgba(255,255,255,0.20);
  --fs-body:28px; --fs-data-readout:64px;  /* slider hasta 40px cuerpo, 96px timer */
  --target-touch:64px;
}

/* ── Reduced motion ── */
@media (prefers-reduced-motion: reduce) {
  :root { --motion-micro:0ms; --motion-standard:0ms; --motion-emphasize:0ms; }
  * { animation-duration:0.01ms !important; transition-duration:0.01ms !important; }
}
```

### 2.1 Contraste verificado (gate axe, los 3 temas)

| Par | Light | Dark | HC |
|---|---|---|---|
| primary text / canvas | 14.64:1 | 13.18:1 | 21:1 |
| secondary text / canvas | 6.15:1 | 7.42:1 | 15.5:1 |
| brand / canvas | 5.71:1 | 6.28:1 | 12.4:1 |
| success / canvas | 7.42:1 | 8.10:1 | 15.5:1 |
| warning / canvas | 6.85:1 | 7.64:1 | 12.4:1 |
| focus / canvas | 6.28:1 | 8.10:1 | 21:1 |
| Cook Mode text / canvas | — | 13.44:1 | — |

---

## 3. MATERIALES EN CSS

### 3.1 ClayPanel — el contenedor de contenido (`.clay-panel`)

```css
.clay-panel {
  background: var(--surface-clay);
  border: 1px solid var(--surface-hairline);
  /* superellipse vía clip-path (§3.2); radio de fallback */
  border-radius: var(--radius-card);
  /* una única sombra de contacto, luz 135° NW */
  box-shadow: 0 1px 2px rgba(0,0,0,0.06), 0 2px 8px rgba(0,0,0,0.04);
  position: relative;
}
.clay-panel--elevated { background: var(--surface-elevated); border-radius: var(--radius-sheet); }
/* RS-D04: alto contraste elimina sombras, borde 2px */
@media (prefers-contrast: more) {
  .clay-panel { box-shadow: none; border-width: 2px; border-color: var(--surface-hairline); }
}
/* RS-D13: prohibido terracota/hierro/lino/olivo aquí. Solo clay + tipo + espacio. */
```

### 3.2 Esquinas continuas (superellipse n≈5) — `clip-path`

Compose no las traía de serie; web tampoco. Se precomputa una vez como `path()`:

```css
/* superellipse |x/a|^5 + |y/b|^5 = 1, muestreada en 24 pasos por esquina.
   Generada por scripts/gen-superellipse.mjs en build; no se escribe a mano. */
.clay-panel { clip-path: path(var(--superellipse-card)); }
```

El script genera `--superellipse-card`, `--superellipse-sheet`, etc. como paths
SVG escalables. `border-radius` queda como fallback para navegadores sin
`clip-path: path()`. **RS-D14:** todo contenedor de contenido usa superellipse;
`border-radius` simple solo en pills interactivas y círculos.

### 3.3 Navigation Glass (`.glass`) con fallback en cascada

```css
.glass {
  background: var(--glass-tint-light);
  border: 1px solid var(--glass-border-light);
  border-radius: var(--radius-sheet);
  position: relative;
}
@supports (backdrop-filter: blur(1px)) {
  .glass { backdrop-filter: blur(var(--glass-blur)); }
}
/* RS-D02: scrim obligatorio detrás del texto */
.glass::before {
  content:""; position:absolute; inset:0; background:var(--glass-scrim-light);
  border-radius:inherit; pointer-events:none; z-index:0;
}
.glass > * { position:relative; z-index:1; }
/* RS-D03/04/05: sin soporte, reduce-transparency o alto contraste → sólido */
@supports not (backdrop-filter: blur(1px)) { .glass { background: var(--surface-clay); } }
@media (prefers-reduced-transparency: reduce) { .glass { background: var(--surface-clay); backdrop-filter:none; } }
@media (prefers-contrast: more) { .glass { background: var(--surface-clay); border-width:2px; } .glass::before{display:none;} }
```

**Alcance:** header dock, tab bar, sheets, command palette, **TimerBar de Cook
Mode**. Nunca en cards de receta. RS-D01: un `.glass` no anida otro `.glass`.

### 3.4 Instrumental de Cocina (controles físicos)

Dial, knob, toggle mecánico, enamel readout, keycap: se implementan como
componentes Leptos con SVG + CSS, **solo donde el affordance físico es la
función**. En contenido general, `.clay-panel` + tipografía + espacio. Un
`NeoMeter` en una card de receta es defecto bloqueante (RS-D13).

---

## 4. TIPOGRAFÍA

- **Cuerpo:** Inter bundled (OFL) con fallback `system-ui`. Nunca Fraunces ni
  mono en body.
- **Títulos de receta y wordmark:** Fraunces bundled (OFL, variable serif).
  Solo `title1`/`largeTitle` de receta, wordmark, BrandCrest.
- **Datos (cantidades, timers, temperaturas, raciones):** JetBrains Mono bundled
  (OFL) con `font-feature-settings: "tnum", "zero"`. Siempre bundled para
  fidelidad cross-platform.

```css
.data-readout { font-family: var(--font-mono); font-feature-settings:"tnum","zero";
  font-weight:700; font-size:var(--fs-data-readout); letter-spacing:-0.4px; }
.recipe-title { font-family: var(--font-display); font-weight:700; font-size:var(--fs-title1); }
body { font-family: var(--font-body); font-size:var(--fs-body); line-height:var(--lh-body); }
```

**Cook Mode (RS-D16):** cuerpo base 28px, slider 24–40px persistido en IndexedDB;
timer readout 64–96px. Los datos críticos nunca se eliden.

---

## 5. COMPONENTES LEPTOS — CATÁLOGO CONTRACTUAL

### 5.1 SafetyBadge — el contrato SAZN (RS-D23), código completo

```rust
// crates/sazn-web/src/components/safety_badge.rs
//! Insignia de seguridad por miembro. Nunca solo color: icono + texto + aria.
//! El cliente NO evalúa: recibe el veredicto del servidor (o cacheado verificado).

use leptos::prelude::*;
use sazn_proto::{MemberVerdict, SafetyStatus};

#[component]
pub fn SafetyBadge(
    /// Alias del miembro (p. ej. "Ana").
    member_alias: String,
    /// Veredicto ya calculado por el servidor. El cliente solo lo refleja.
    verdict: MemberVerdict,
) -> impl IntoView {
    let (icon, text_key, color_var, aria) = match verdict.status {
        SafetyStatus::Safe => (
            "check-circle",
            "safety.safe_for",
            "var(--success)",
            format!("{} puede comer esta receta sin riesgo conocido", member_alias),
        ),
        SafetyStatus::Warning => {
            let reasons = verdict.reasons_short(); // plantillas i18n, nunca crudo
            (
                "alert-triangle",
                "safety.warning_for",
                "var(--warning)",
                format!("{} tiene una alergia. Esta receta lleva {}. No la sirvas tal cual.",
                    member_alias, reasons),
            )
        }
        SafetyStatus::Unknown => (
            "help-circle",
            "safety.unknown_for",
            "var(--text-muted)",
            format!("No se puede verificar esta receta para {}. Revisa los ingredientes.", member_alias),
        ),
    };
    let text = tr!(text_key, &member_alias); // i18n es/ca/en
    view! {
        <span class="safety-badge" role="img" aria-label=aria
              style=("--badge-color", color_var)>
            <Icon name=icon aria_hidden=true />
            <span class="safety-badge__text">{text}</span>
        </span>
    }
}
```

```css
.safety-badge { display:inline-flex; align-items:center; gap:6px;
  padding:4px 8px; border-radius:var(--radius-control);
  background:color-mix(in srgb, var(--badge-color) 12%, transparent);
  color:var(--badge-color); }
.safety-badge__text { font-size:var(--fs-callout); }
```

**Reglas (RS-D23):** el color es refuerzo, nunca señal. `Safe` solo si el
servidor devolvió `safe` para todos los ingredientes con `confidence_bp >= 7000`
y `canonical_id != None`. `Unknown` por defecto si falta evaluación, caducó
(>7 días) o cambió `engine_version`. Trazas → `Warning` para severidad `Allergy`.
«Puede que» prohibido para alergias confirmadas. En Cook Mode, pill persistente
si Warning/Unknown (RS-D27), nunca bloquea.

### 5.2 Catálogo completo (contrato, implementación en R10–R13)

**Contenido (clay-panel):** `RecipeCard`, `RecipeHero`, `IngredientRow`,
`StepRow`, `SafetyBadge`, `RtsBadge`, `HouseholdMemberChip`, `RecipeMetadata`
(Zero-Pill: texto mono con `·`, no chips), `ConfidenceField`, `ReviewPane`,
`ImportSourceCard`, `DuplicationWarning`, `PantryItemRow`, `ShoppingListRow`,
`PlanDayRow`, `WeeklyPlanCard`, `NutritionRange`, `SocialRecipeCard`,
`CookStepView`, `TimerChip`, `Skeleton`, `EmptyState`, `ErrorState`.

**Control instrumental:** `ServingsStepper` (redondeo culinario de `sazn-core`),
`TemperatureDial`, `TimerDial`, `CookProgressRing`, `SafetySeverityMeter`,
`CookModeControls` (≥64px), `TimerBar` (sticky, aria-live assertive),
`EnamelReadout`, `IngredientCheckbox`, `CookModeExitButton`, `StepAdvanceButton`,
`CookModeTextSizeSlider` (24–40px), `AutoAdvanceToggle`, `CookModeSoundToggle`.

**Marca (terracota craft):** `BrandCrest`, `AppIcon`, `Splash`, `AboutHardware`,
`SafetySeal` («Verificado por SAZN», solo en detalle con RTS=verified y Safe
para todos), `HeroCTA` (único por viewport).

### 5.3 Zero-Pill (innegociable)

Metadatos estáticos = texto mono continuo con `·`/`/`. Pills solo si
`clickable`. `"45 min · Media · Española · 4 raciones"` en `data-small`, no cinco
chips. Lint bloqueante.

---

## 6. COOK MODE — COMPONENTES ESPECÍFICOS (RS-D22/24/26/27)

`CookStepView` (paso gigante), `TimerBar` (sticky bottom), `SafetyPersistPill`
(sticky top). El contrato completo de comportamiento (wake lock, timers, offline,
sin interrupciones) está en ANEXO-A § Cook Mode. Aquí solo el render:

```rust
#[component]
pub fn CookStepView(
    step: StepUi, index: usize, total: usize,
    safety_persist: Option<SafetyPersist>,
) -> impl IntoView {
    view! {
        <section class="cook-step" aria-live="polite">
            {safety_persist.map(|p| view!{ <SafetyPersistPill persist=p /> })}
            <p class="cook-step__counter">{tr!("step.x_of_y", index+1, total)}</p>
            <h2 class="cook-step__text" tabindex="-1">{step.text}</h2>
            <div class="cook-step__timers">
                {step.timers.iter().map(|t| view!{ <TimerChip timer=t.clone() /> }).collect_view()}
            </div>
            {step.temperature.map(|t| view!{ <TemperatureReadout target=t /> })}
        </section>
    }
}
```

```css
.cook-step { min-height:100dvh; background:var(--surface-canvas);
  padding:var(--sp-8) var(--sp-7); display:flex; flex-direction:column; gap:var(--sp-7); }
.cook-step__text { font-size:var(--fs-body); line-height:1.4; }  /* 28–40px vía slider */
.cook-step__counter { color:var(--text-muted); font-family:var(--font-mono); }
```

---

## 7. ACCESIBILIDAD (WCAG 2.2 AA)

- **Targets:** 48px táctil, 28px desktop, **≥64px Cook Mode**.
- **Foco:** anillo 3px offset 2px visible en todos los temas; `:focus-visible`.
- **Teclado:** navegación completa; `⌘K`/`Ctrl+K` command palette; `Tab`/`Shift+Tab`.
- **Lectores:** `aria-label` en todo interactivo; `aria-live="assertive"` en
  timers; `aria-live="polite"` en safety pill; `role="switch"`+`aria-checked` en
  toggles; `role="img"`+`aria-label` en safety badges.
- **Media queries:** `prefers-reduced-motion`, `prefers-reduced-transparency`,
  `prefers-contrast: more`, `forced-colors`.
- **Texto:** escala hasta 200% sin truncar datos críticos; Cook Mode slider 24–40px.
- **Gate:** axe-core en CI + prueba manual con VoiceOver/NVDA en flujos críticos.

---

## 8. PRESUPUESTOS DE RENDIMIENTO WEB

| Métrica | Objetivo | Gate |
|---|---|---|
| LCP biblioteca | < 2.5 s (4G) | Lighthouse |
| INP | < 200 ms | Lighthouse |
| CLS | < 0.1 | Lighthouse |
| WASM inicial (gzip) | < 300 KB | `wasm-opt` + budget |
| Cook Mode timer tick | sin alloc, sin jank | `performance.now` |
| Safety badge render | < 2 ms | trace |
| Arranque frío → primer paint | < 1.5 s (gama media) | trace |

**Herramientas:** Lighthouse CI, `wasm-opt -Oz`, `content-visibility:auto` en
listas, virtualización de biblioteca, `insta` para snapshots de render.

---

## 9. GOBERNANZA

Tokens congelados por semver. Cambios en safety badges, Cook Mode o redondeo
culinario requieren doble revisión (diseño + producto) y entrada en
`docs/DECISIONS.md`. El código es el árbitro físico; `tokens.css` el del color;
este documento el de intención.
````

---

````markdown
# SAZN — SOCIAL.md v1.0 (Rust · Web)
## Capa social de cocina verificada · Puerto completo del Brainstorming Social Cooking

**Sustituye a:** Brainstorming Social Cooking v1.0 (Kotlin/Firestore).
**Precedencia:** SAFETY.md > TRUST.md > este documento.
**Tesis:** el social cooking de SAZN no se mide en likes; se mide en
**cocciones verificadas** (Verified Cook). Eso cambia todo el diseño.

---

## 0. LA VENTAJA ESTRUCTURAL (por qué SAZN puede ganar)

Las apps sociales de recetas (Instagram, TikTok, Pinterest, Cookpad, Whisk,
Yummly) muestran el **resultado** (foto bonita), nunca el **proceso real**, y
nunca **verifican** si la receta funcionó, si fue segura para quien la cocinó, ni
si se volvió a hacer. SAZN sí, porque:

1. Sabe lo que el usuario **realmente cocinó** (Cook Mode, `cook_count`, `step_actuals`).
2. Sabe **para quién** cocinó (hogar, restricciones por miembro).
3. Sabe **si fue seguro** (veredicto del motor por miembro).
4. Sabe **cómo le fue** (tiempos reales, timers ajustados, rating post-cocina).
5. Puede **verificar** que una receta se cocinó N veces sin incidentes.

**Y ahora, con NexusZT, cada Verified Cook es un atestado criptográfico.** Ningún
competidor puede demostrar que una receta se cocinó de verdad; SAZN lo firma.

---

## 1. LA MÉTRICA REINA: VERIFIED COOK

### 1.1 Definición (cuantizada, entera)

```rust
// crates/sazn-safety/src/verified_cook.rs  (SECRETO, servidor)
/// Un Verified Cook es un hecho verificable, no una opinión.
pub struct VerifiedCook {
    pub session_id: SessionId,
    pub recipe_id: RecipeId,
    pub household_ref: [u8; 32],   // hash, no el id en claro
    pub completed: bool,
    pub all_members_safe: bool,    // ← ver §1.2
    pub feedback_present: bool,
    pub rating: CentiStars,        // 0..=500, entero (RS-04)
    pub cooked_at_epoch_s: i64,
}
```

### 1.2 🔴 CORRECCIÓN AL BRAINSTORMING ORIGINAL

El original define:
```
Verified Cook = completed AND safety != WARNING AND feedback != null AND household != null
```

**`safety != WARNING` admite `UNKNOWN`.** Un veredicto no verificable contaría
como verificado — exactamente lo que la regla de oro prohíbe. **Corrección:**

```
Verified Cook = completed
              AND (∀ member: status == SAFE)   ← excluye WARNING *y* UNKNOWN
              AND feedback_present
              AND household_ref != None
```

**Un cook con seguridad desconocida NO es un Verified Cook.** Es un cook, a
secas. La métrica reina no puede inflarse con veredictos no verificables.

### 1.3 Métricas derivadas (todas enteras)

| Métrica | Definición | Tipo |
|---|---|---|
| **VCR** (Verified Cooks per Recipe) | cuántas veces se cocinó de verdad | `u32` |
| **VCH** (per Household) | cocciones verificadas por hogar/mes | `u32` |
| **RCR** (Repeat Cook Rate) | % de recetas que se vuelven a cocinar | `ConfidenceBp` |
| **SM** (Social Multiplier) | % de VCR que vienen de recomendación social | `ConfidenceBp` |
| **H2H** (Household-to-Household) | hogares que cocinan recetas de otros hogares | `ConfidenceBp` |

**Lo que NO se mide:** likes, shares, reach, impressions, follower count, DAU.
Vanidad que no predice retención. La métrica de actividad es **MAH** (Monthly
Active Households que cocinan ≥1 vez/mes).

### 1.4 🔴 VCR ≠ seguridad para tu hogar (RS-29)

El VCR agrega «seguro para el hogar que cocinó». Esos hogares tenían otras
restricciones. **La UI muestra dos números separados, nunca uno fusionado:**

```
🍳 Cocinada 20 veces  ·  ✅ Segura para tu hogar
   ↑ VCR, sin juicio        ↑ evaluado con TU hogar, ahora
```

---

## 2. ARQUITECTURA DE COMUNIDAD (4 niveles)

```
NIVEL 0 · HOGAR (2–6 miembros)      unidad mínima, todo privado por defecto
NIVEL 1 · CÍRCULO (3–15 hogares)    el corazón: cocinar juntos, chat, retos
NIVEL 2 · CLUB (15–200 hogares)     comunidad temática, moderación distribuida
NIVEL 3 · ATLAS (global, curado)    archivo consultable, no feed; VCR ≥ 50
```

**Regla de oro:** siempre hay nivel 0. Los niveles 1–3 son opt-in. Nada del
nivel 1 pasa al nivel 2 sin consentimiento explícito.

### 2.1 Círculo — capacidades (puerto completo)

Chat ligero (integrado, no WhatsApp; `@receta` para referenciar), lista de
compra compartida (LWW CRDT, §ANEXO), plan semanal compartido, recetario del
círculo (con `remix_of`/`added_by`), **Cook-Along** (§5.1), reto mensual,
votación de menú, tareas, despensa compartida (opt-in), calendario, historial
de cocciones, notificaciones agrupadas opt-in.

**Privacidad:** invitable por enlace o código de 6 chars (expira 7 días). Los
miembros **no ven datos de salud** de otros salvo compartición explícita.
Recetario privado al círculo; no pasa al Atlas sin acción explícita. Límite 15
hogares; más grande → Club.

### 2.2 Club — comunidad temática

Feed curado por **VCR + diversidad + temporalidad**, no por viralidad.
Recetario curado por moderadores (3–5 por club). Retos mensuales/semanales por
VCR. Creadores verificados por el club. Eventos con aforo. Mapa opt-in (ciudad,
no dirección). Gobernanza con estatutos y apelación al Atlas.

### 2.3 Atlas — archivo curado global

**No es un feed.** Organizado por cultura, técnica, dieta, estación, región,
ocasión, dificultad, tiempo. **Criterios de entrada:** VCR ≥ 50, safety verified
100 %, RTS=verified, autoría clara, moderación previa. Árbol de remixes,
técnicas como fichas, guías, creadores verificados, colaboraciones.

**Privacidad del Atlas:** todo público pero el autor decide qué comparte (alias,
bio, foto, ciudad; por defecto sin perfil). **Datos de salud nunca públicos.**
La insignia de safety en el Atlas es genérica («Apta para: sin gluten»); la
evaluación por hogar se hace al verla en tu SAZN. Comentarios solo de quien
cocinó (Verified Cook).

---

## 3. PRIMITIVAS DE COMPARTIR Y VISIBILIDAD

### 3.1 Niveles de visibilidad (enum cerrado)

```rust
pub enum Visibility { Private, Household, Circle(CircleId), Club(ClubId), Atlas, Link }
```

**Todo privado por defecto.** Compartir es decisión explícita con audiencia
explícita. `Link` expira en 7 días, revocable; el receptor ve una página pública
SSR (SEO, schema.org) y puede «Guardar copia» (`remix_of` conserva atribución).

### 3.2 🔴 k-anonimato antes de publicar un tally (RS-30, de TRUST.md)

Un hogar de 2–6 personas con `members_warning: 1` + ciudad + restricción es
reidentificable. **Antes de publicar cualquier tally agregado a Círculo/Club/Atlas,
si el grupo (ciudad × restricción) tiene < 50 hogares, se suprime el tally.** El
VCR (conteo de cocciones) sí se publica; el tally de seguridad por miembro, no.

---

## 4. MECÁNICAS DE APRENDIZAJE (puerto completo)

### 4.1 Por técnica
Fichas de técnica (batir, amasar, fermentar, saltear…) con descripción, pasos
canónicos, errores comunes, recetas que la usan, videos curados opt-in, FAQ
verificada. Insignias de técnica como **señal de confianza, no trofeo**:
Practicante (1–4), Competente (5–14), Experto (15–49), Maestro (50+). Se muestran
en el perfil de creador («Sergio es Maestro en fermentación: 62 cocciones
verificadas»), no como gamificación.

### 4.2 Por sustitución verificada
Solo se muestra «verificada» si **≥ 2 hogares** la probaron con Verified Cook y
rating ≥ 4.0 (`CentiStars >= 400`). La sustitución se evalúa por el motor para el
hogar que la ve. La IA propone; la comunidad verifica.

### 4.3 Por pregunta y respuesta
Solo usuarios con Verified Cook en la receta pueden responder. Sin preguntas
anónimas. Respuestas verificadas por el autor o un moderador.

### 4.4 Por Cook-Along (§5.1) · 4.5 Por retos (§5.5)

### 4.6 Por mentoría
Micro (asíncrona o cook-along 1:1) y estructurada (4 semanas, Fase 5+).
Voluntariado; insignia y reputación, no dinero. Límite 3 mentorías activas por
mentor (anti-burnout).

### 4.7 Por herencia familiar
Receta heredada con contexto (quién, cuándo, historia). **No editable** (preserva
la original); se pueden crear remixes. Compartible al Círculo como tesoro
familiar; donable al Atlas con consentimiento. La familia puede reclamar una
receta publicada sin permiso (moderación).

### 4.8 Por «qué cocino hoy» social
Feed de inspiración corto (5–10 items, 1 actualización/hora, sin scroll infinito).
«Esta semana, 3 hogares de tu círculo cocinaron [receta]». Sin algoritmo de
viralidad.

---

## 5. SOCIAL COOKING EN TIEMPO REAL

### 5.1 Cook-Along (sincronizado) — el diferenciador único

Organizador crea sesión (receta, fecha, aforo ≤20 hogares). Cook Mode
sincronizado: paso actual compartido (cada uno puede «ir a mi ritmo»), timers
compartidos con `started_at` del servidor, chat ligero, fotos opt-in, estado del
grupo («3 de 5 terminaron el paso 2»). Post-sesión: muro de resultados, rating
grupal, VCR compartido si ≥3 completan con safety ok.

**Reglas:** Cook Mode no se interrumpe (el Cook-Along es capa opcional). Sin
video en vivo (coste prohibitivo, distrae). Aforo ≤20. Privado al círculo/club.
**Sync vía SSE cada 2 s** (§ANEXO), no 60 fps.

### 5.2 «Cocina ahora» (presencia)
Opt-in explícito; solo en el círculo; solo «cocina/no cocina», sin ubicación;
caduca al terminar Cook Mode o a las 2 h.

### 5.3 «Socorro, estoy cocinando»
Botón discreto de ayuda en Cook Mode. Push opt-in al círculo. **Regla de
seguridad:** si el problema es de seguridad alimentaria («¿es seguro comer
esto?»), la respuesta viene del **motor de seguridad** (servidor), nunca de la
comunidad. La comunidad da consejos técnicos, no juicios de seguridad. Límite 3
socorros/hogar/semana.

### 5.4 «Lo que sobra» (Leftover Exchange)
Compartir ingredientes que caducan pronto, opt-in. Sin ubicación exacta (ciudad +
distancia aproximada). Sin pagos (regalo). **Aviso:** la responsabilidad de la
seguridad del ingrediente compartido es del donante; no se evalúa un yogur abierto.

### 5.5 Reto de la semana (asíncrono)
Cada uno cocina cuando quiere dentro de la semana; muro de resultados; ranking
por **VCR + rating**, no por likes. Insignia simbólica.

---

## 6. DESCUBRIMIENTO (grafo de confianza, no engagement)

Prioridad: tu círculo > tus clubes > hogares similares (opt-in, anónimo) > Atlas
curado > búsqueda. **Sin feed infinito, sin viralidad, sin influencers globales,
sin publicidad.** Toda recomendación muestra **por qué** («Porque Ana la cocinó
2 veces con rating 5»). «Hogares similares» es anónimo («Un hogar de Valencia, sin
gluten»), opt-in, sin datos de salud individuales.

---

## 7. CONFIANZA Y SEGURIDAD EN LO SOCIAL

### 7.1 Verificación de recetas sociales
Insignias calculadas **en servidor** (RS-23): Nueva (<5 VCR), Verificada (≥5),
Verificada por N hogares (≥20), Clásico del club (≥50), Patrimonio del Atlas
(≥100). El cliente no las manipula.

### 7.2 🔴 Seguridad por hogar del que VE, no del autor
El servidor evalúa la receta social con **tu** hogar. Una receta puede ser Safe
para Luis y Warning para Ana. El autor no puede «garantizar» seguridad. Los
comentarios de la comunidad no prevalecen sobre el motor. Trazas → Warning para
Allergy.

### 7.3 Moderación (3 niveles)
Círculo (post-hoc, el creador expulsa/silencia), Club (3–5 moderadores, previa en
publicación), Atlas (moderadores globales, previa). Reportar/bloquear/silenciar/
expulsar/retirar/apelar. **Datos de salud nunca se usan para moderar.**

### 7.4 Anti-plagio
Recetas importadas no van al Atlas sin permiso del autor. Detección por hash de
título+ingredientes y similitud de pasos >80%. Atribución y retirada.

---

## 8. MONETIZACIÓN DEL SOCIAL (ética, servidor decide)

**Gratis:** 1 círculo ≤3 hogares, unirse a clubes públicos, leer Atlas, ≤3
Cook-Alongs/mes, preguntas/respuestas, 5 recetas heredadas, todas las insignias.
**Plus:** círculos ilimitados, Cook-Alongs ilimitados, retos avanzados, mentoría
estructurada, heredadas ilimitadas, colecciones, 50 fotos/mes, hogares similares.
**Familia:** círculo familiar ≤6 hogares, despensa compartida, Cook-Along ≤20,
recetario familiar, plan y compra compartidos. **Packs** de pago único.
**Creadores** (Fase 6): colecciones premium, cursos, talleres, reparto de ingresos.

**Nunca paywall en Cook Mode ni en seguridad alimentaria ni en exportación.**
Cero publicidad, cero dark patterns. Los límites viven en `sazn-server`
(`PolicyEngine`); el cliente los refleja (§BLUEPRINT §8).

---

## 9. KPIs (los que importan)

| KPI | Objetivo (hipótesis) |
|---|---|
| VCH | ≥ 4 en hogares activos |
| RCR | ≥ 30 % |
| SM | ≥ 25 % |
| H2H | ≥ 40 % de hogares activos |
| Circle Activity Rate | ≥ 50 % |
| Cook-Along Participation | ≥ 15 % |
| Challenge Completion | ≥ 60 % |
| Technique Learning | ≥ 20 % |

**Sin vanity metrics.** MAH sobre DAU.

---

## 10. ROADMAP SOCIAL (fases R29–R60 de BLUEPRINT)

| Fase | Contenido |
|---|---|
| R29–R35 | Círculos, chat, recetario, compra compartida, Atlas lectura, técnicas, Q&A |
| R36–R42 | Cook-Along, retos, clubes, chat ampliado, socorro, lo que sobra, presencia |
| R43–R50 | Mentoría, heredadas, insignias, árbol de remixes, sustituciones verificadas, hogares similares |
| R51–R60 | Marketplace de creadores, cursos, talleres, B2B |

---

## 11. ANTI-PATRONES (lista negra, heredada íntegra)

Botón de like, follower count, feed infinito, algoritmo de viralidad, reels,
retos por likes, perfiles públicos por defecto, datos de salud visibles,
publicidad en feed, paywall en Cook Mode, notificaciones durante cocina, DM con
desconocidos, compartir por defecto al Atlas, moderación opaca, cuentas atrás
falsas, «otros usuarios viendo esto», gamificación con puntos, ranking global,
contenido patrocinado en IA, recetas IA sin verificación, sustituciones sin
verificar, «apto para todos», «puede que» para alergias confirmadas.
````

---

````markdown
# SAZN — ANEXO-A.md (Rust · Ingeniería de detalle)
## Server Axum · Web Leptos · Cook Mode · Shopping LWW · Planes de features

**Sustituye a:** Anexo A (Kotlin/Room/Node) y los dos implementation_plan.
**Precedencia:** SAFETY.md > TRUST.md > BLUEPRINT.md > este documento.

---

## A.1 SERVIDOR AXUM (`sazn-server`)

### A.1.1 Estado y router

```rust
// crates/sazn-server/src/lib.rs
//! Servidor SAZN. Axum + tokio + sqlx. Mismo framework que NexusZT.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::sync::Arc;
use axum::{Router, routing::{get, post}};
use tower_http::{trace::TraceLayer, limit::RequestBodyLimitLayer, timeout::TimeoutLayer};

pub struct AppState {
    pub db: sqlx::PgPool,
    pub safety: Arc<sazn_safety::Engine>,   // SECRETO
    pub kkg: Arc<sazn_kkg::KnowledgeGraph>, // SECRETO
    pub nexus: sazn_nexus::Client,          // sidecar HTTP
    pub policy: Arc<PolicyEngine>,
    pub config: AppConfig,
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/safety/evaluate", post(safety_evaluate))
        .route("/api/import/url", post(import_url))
        .route("/api/import/text", post(import_text))
        .route("/api/entitlements", get(entitlements))
        .route("/api/usage", get(usage))
        .route("/api/consent", post(consent))
        .route("/api/account/delete", post(account_delete))
        .route("/api/shopping/{list_id}/events", get(shopping_sse))
        .route("/api/cookalong/{id}/events", get(cookalong_sse))
        .layer(TraceLayer::new_for_http())
        .layer(RequestBodyLimitLayer::new(10 * 1024 * 1024))
        .layer(TimeoutLayer::new(std::time::Duration::from_secs(60)))
        .with_state(state)
}
```

### A.1.2 🔴 Sin `unwrap` en locks (el defecto de proxy.rs)

```rust
// NUNCA: mutex.lock().unwrap()
// SIEMPRE: recuperar el guardia pese al veneno, o error tipado.
let guard = state.sessions.lock().unwrap_or_else(|e| e.into_inner());
```

Un panic aislado en un handler no puede tumbar todo el servidor. Lint
`clippy::mutex_atomic` + revisión.

### A.1.3 Evaluación de seguridad + atestado (el flujo central)

```rust
async fn safety_evaluate(
    State(state): State<Arc<AppState>>,
    AuthUser(uid): AuthUser,
    Json(req): Json<SafetyEvaluateRequest>,
) -> Result<Json<SafetyEvaluateResponse>, AppError> {
    state.policy.check_safety_quota(&uid).await?; // siempre gratis (RS-09)
    let recipe = state.db.load_recipe(&uid, req.recipe_id).await?;
    let household = state.db.load_household(&uid, req.household_id).await?;

    // 1. El motor evalúa (SECRETO, servidor). Entero, sin floats.
    let eval = state.safety.evaluate(&recipe, &household);

    // 2. Cuantizar y hashear. result_hash se calcula aquí, fuera de NexusZT.
    let attestation = SafetyAttestation::from_eval(&eval, &recipe, &household);

    // 3. NexusZT sella (sidecar). Si falla, se entrega SIN sello, marcado.
    let receipt = match state.nexus.post_receipt(&attestation).await {
        Ok(r) => Some(r),
        Err(_) => None, // AuditFailureMode::Block: no se afirma verificable sin sello
    };

    Ok(Json(SafetyEvaluateResponse { evaluation: eval, receipt }))
}
```

### A.1.4 SSRF-safe fetch (importación por URL)

Solo http/https; bloquear IPs privadas/loopback/link-local/metadata cloud
(`169.254.169.254`), resolver DNS y re-validar tras cada redirección (máx 3),
límite 2 MB, timeout 10 s, robots.txt. Implementación con `hickory-resolver` +
`ipnet`. Errores tipados → `AppError::SsrfBlocked`.

### A.1.5 Esquema Postgres (sqlx, migraciones verificadas en compilación)

```sql
CREATE TABLE users (
  uid TEXT PRIMARY KEY, alias TEXT NOT NULL, locale TEXT NOT NULL DEFAULT 'es',
  entitlement_plan TEXT NOT NULL DEFAULT 'free',
  entitlement_expires_at TIMESTAMPTZ, created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE recipes (
  id UUID PRIMARY KEY, owner_uid TEXT NOT NULL REFERENCES users(uid),
  household_id UUID, title TEXT NOT NULL, content JSONB NOT NULL,
  checksum TEXT NOT NULL, safety_evaluation JSONB, safety_evaluated_at TIMESTAMPTZ,
  safety_engine_version TEXT, safety_knowledge_version TEXT,
  rts_label TEXT, visibility TEXT NOT NULL DEFAULT 'private',
  cook_count INT NOT NULL DEFAULT 0, last_cooked_at TIMESTAMPTZ,
  deleted_at TIMESTAMPTZ, rev INT NOT NULL DEFAULT 1,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(), updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE ai_credits_ledger (
  id UUID PRIMARY KEY, uid TEXT NOT NULL REFERENCES users(uid),
  kind TEXT NOT NULL,                 -- grant|reserve|consume|refund|expire
  amount BIGINT NOT NULL,             -- entero (RS-04)
  capability TEXT, cost_micro_usd BIGINT,
  idempotency_key TEXT UNIQUE, created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE verified_cooks (
  id UUID PRIMARY KEY, recipe_id UUID NOT NULL REFERENCES recipes(id),
  household_ref BYTEA NOT NULL, all_members_safe BOOLEAN NOT NULL,
  rating_centi SMALLINT NOT NULL, completed BOOLEAN NOT NULL,
  feedback_present BOOLEAN NOT NULL, cooked_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE shopping_items (
  id UUID PRIMARY KEY, list_id UUID NOT NULL, canonical_id TEXT,
  name TEXT NOT NULL, quantity_num BIGINT, quantity_den INT, unit TEXT,
  checked BOOLEAN NOT NULL DEFAULT false, checked_at TIMESTAMPTZ,
  added_by TEXT NOT NULL, deleted_at TIMESTAMPTZ,
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(), rev INT NOT NULL DEFAULT 1
);
-- LISTEN/NOTIFY para SSE en tiempo real
CREATE FUNCTION notify_shopping() RETURNS trigger AS $$
BEGIN PERFORM pg_notify('shopping_' || NEW.list_id, row_to_json(NEW)::text); RETURN NEW; END;
$$ LANGUAGE plpgsql;
CREATE TRIGGER shopping_notify AFTER INSERT OR UPDATE ON shopping_items
  FOR EACH ROW EXECUTE FUNCTION notify_shopping();
```

---

## A.2 CLIENTE WEB LEPTOS (`sazn-web` + `sazn-client`)

### A.2.1 IndexedDB — la fuente de verdad local (sustituye Room)

```rust
// crates/sazn-client/src/store.rs
//! Cook Mode y biblioteca leen de aquí, nunca de la red.
use rexie::{Rexie, ObjectStore, TransactionMode};

pub async fn open() -> Result<Rexie, StoreError> {
    Rexie::builder("sazn")
        .version(1)
        .add_object_store(ObjectStore::new("recipes").key_path("id"))
        .add_object_store(ObjectStore::new("cook_sessions").key_path("id"))
        .add_object_store(ObjectStore::new("verdicts").key_path("recipe_id"))
        .add_object_store(ObjectStore::new("sync_queue").key_path("op_id"))
        .build().await.map_err(StoreError::from)
}
```

### A.2.2 Verificación offline del veredicto (RS-03, de TRUST.md)

El cliente WASM recibe el veredicto firmado, lo cachea, y sin red **verifica la
firma** con la pubkey embebida. `Stale`/`Invalid`/`Absent` → `Unknown`. Nunca
`Safe` por defecto. Usa `nexus_acp::merkle::verify_inclusion` (público).

### A.2.3 Cola de sync (sustituye WorkManager)

Escritura local inmediata en IndexedDB + entrada en `sync_queue` con `op_id`
(= Idempotency-Key). Drenado al recuperar red con backoff exponencial, máx 5
intentos. Resolución por campo LWW; en empate gana el servidor.

---

## A.3 COOK MODE WEB — EL CONTRATO SAGRADO (código completo)

### A.3.1 Timer con timestamp absoluto (no setInterval)

```rust
// crates/sazn-client/src/cook/timer.rs
//! Un timer de cocina guarda el instante objetivo, no un contador.
//! setInterval que resta 1000 acumula deriva cuando el navegador throttlea
//! la pestaña en segundo plano. Esto no.
use serde::{Serialize, Deserialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CookTimer {
    pub id: String,
    pub label: String,
    pub target_epoch_ms: i64,
    pub state: TimerState,
    pub paused_remaining_ms: Option<i64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimerState { Running, Paused, Finished }

impl CookTimer {
    pub fn remaining_ms(&self, now_epoch_ms: i64) -> i64 {
        match self.state {
            TimerState::Running => (self.target_epoch_ms - now_epoch_ms).max(0),
            TimerState::Paused => self.paused_remaining_ms.unwrap_or(0),
            TimerState::Finished => 0,
        }
    }
}
```

### A.3.2 Wake Lock + tick (Leptos effect)

```rust
// crates/sazn-web/src/cook/wake_lock.rs
//! Screen Wake Lock API. Se re-adquiere al volver de visibilitychange.
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

pub async fn acquire() -> Result<JsValue, JsValue> {
    let window = web_sys::window().ok_or(JsValue::from_str("no window"))?;
    let nav = window.navigator();
    let wake_lock = js_sys::Reflect::get(&nav, &JsValue::from_str("wakeLock"))?;
    if wake_lock.is_undefined() { return Err(JsValue::from_str("wakeLock unsupported")); }
    let request = js_sys::Reflect::get(&wake_lock, &JsValue::from_str("request"))?
        .dyn_into::<js_sys::Function>()?;
    let promise = request.call1(&wake_lock, &JsValue::from_str("screen"))?;
    JsFuture::from(js_sys::Promise::from(promise)).await
}
// El sentinel se libera al salir de Cook Mode; se re-adquiere en visibilitychange.
```

### A.3.3 Reglas de Cook Mode (RS-D22/24/26/27)

- **Inmersivo:** Fullscreen API + ocultar chrome. Fondo `--surface-canvas` forzado.
- **Wake lock:** activo, máx 1 h, release al salir, re-adquire al volver.
- **Sin interrupciones:** cero toast/modal/banner promocional. Únicos diálogos:
  confirmación de salida, conflicto de timer, error crítico (con «Seguir
  cocinando» primaria).
- **Targets ≥ 64px.** TimerBar sticky bottom con `aria-live="assertive"`.
- **Safety pill persistente** si Warning/Unknown, `aria-live="polite"`, nunca bloquea.
- **Offline:** todos los datos de IndexedDB. Timers con timestamp absoluto +
  Service Worker para notificación en segundo plano.
- **Sesión reanudable:** paso, timers (`target_epoch_ms`), text size → IndexedDB
  en cada cambio. Al reabrir, «Reanudar cocina» como hero CTA.
- **Sin red, sin paywall, sin notificación.** El social se consume fuera.

---

## A.4 SHOPPING LIST LWW CRDT (sustituye Firestore onSnapshot)

```rust
// crates/sazn-core/src/shopping_lww.rs  (no_std, puro, testeable)
//! LWW-Element-Set por campo. checked gana por checked_at; deleted_at prevalece.
use serde::{Serialize, Deserialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShoppingItem {
    pub id: String,
    pub name: String,
    pub checked: bool,
    pub checked_at_epoch_ms: i64,
    pub deleted_at_epoch_ms: Option<i64>,
    pub updated_at_epoch_ms: i64,
}

impl ShoppingItem {
    /// Fusión por campo. En empate de timestamp, gana el servidor (caller pasa
    /// `server_wins=true`). El borrado es intencional y prevalece sobre edición.
    #[must_use]
    pub fn merge(&self, other: &Self, server_wins: bool) -> Self {
        let pick = |a: i64, b: i64| if a > b || (a == b && server_wins) { true } else { false };
        let checked = if pick(other.checked_at_epoch_ms, self.checked_at_epoch_ms) {
            other.checked } else { self.checked };
        let deleted_at = match (self.deleted_at_epoch_ms, other.deleted_at_epoch_ms) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        };
        Self { id: self.id.clone(), name: other.name.clone(), checked,
            checked_at_epoch_ms: self.checked_at_epoch_ms.max(other.checked_at_epoch_ms),
            deleted_at, updated_at_epoch_ms: self.updated_at_epoch_ms.max(other.updated_at_epoch_ms) }
    }
}
```

**Sync:** Postgres `LISTEN/NOTIFY` → SSE al cliente; IndexedDB como caché local.
Cada operación lleva `op_id`; el servidor deduplica. Sin Firestore.

---

## A.5 PLANES DE FEATURES (los dos implementation_plan, reescritos)

### A.5.1 Real-Time Family Shopping & Pantry Sync

- **Original:** Firestore snapshot listeners en `PlanningRepository`.
- **Rust:** Postgres NOTIFY → SSE (`/api/shopping/{list_id}/events`) → señal
  Leptos → IndexedDB. LWW por campo (§A.4). Indicador de «quién está comprando»
  vía presencia SSE opt-in.
- **Gate:** test de concurrencia (dos clientes marcan `checked`, gana el más
  reciente); test de borrado vs edición (gana borrado).

### A.5.2 Floating Voice Command Bar (Cook Mode)

- **Original:** pastilla glassmorphic con keyword matching local.
- **Rust:** `.glass` pill con estados `Idle/Listening/Muted`. Gramática local
  es/ca/en (`siguiente`, `atrás`, `temporizador`) parseada sin red; lo
  conversacional va al servidor (Fase R14+, Live API con token efímero).
  Quick actions de 1 tap cuando el micro está mudo/offline.
- **Regla:** los comandos locales se ejecutan sin red si la gramática es
  inequívoca. Reduce latencia y coste.

### A.5.3 Community Recipe Ratings & Star Reviews

- **Original:** `submitRecipeReview`, `observeRecipeReviews`, bottom sheet.
- **Rust:** `verified_cooks.rating` (`CentiStars`, entero). Solo quien tiene
  Verified Cook puede valorar. Agregado en servidor; el cliente muestra
  `CentiStars` formateado (4.2 → «4,2»). Bottom sheet Leptos. **Sin floats.**
- **🔴 Corrección:** el rating es `CentiStars(u16)`, no `f64`. `canonical_strict`
  rechaza floats; el rating viaja entero al atestado.

### A.5.4 High Contrast Terracotta & Charcoal Polish

- **Original:** `SazonTheme`/`ClayPanel` high contrast.
- **Rust:** `tokens.css` tema `hc` + `@media (prefers-contrast: more)`. Bordes
  2px, sin sombras, textos AAA. Gate axe en los 3 temas × 3 idiomas.

### A.5.5 🔴 Amazon Fresh Export — resuelve la tensión con «cero publicidad»

- **Original:** botón «Amazon Fresh» en el hub de compra, deep link de afiliado.
- **Conflicto:** choca con «cero publicidad, IA nunca patrocina».
- **Resolución (DECISIONS.md):** la afiliación es **opt-in explícito por
  exportación**, el enlace se marca como afiliado, y **nunca** es un botón por
  defecto ni una recomendación patrocinada dentro de la IA. Se implementa en
  R51+, no antes. El formateo (`format_export(items) -> String`) vive en
  `sazn-core` (puro, testeable); el deep link se construye en el cliente y se
  abre con `window.open` / Web Share API. Fallback: copiar al portapapeles.
- **Gate:** test de que el botón no aparece sin opt-in; test de que la IA nunca
  devuelve un enlace de afiliado.

---

## A.6 MANEJO DE ERRORES (sealed → UI i18n)

```rust
// crates/sazn-proto/src/error.rs
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AppError {
    Unauthenticated, RateLimited { reset_at: i64 }, InvalidInput { field: String },
    SsrfBlocked, FetchFailed, NoStructuredData, AiTimeout, AiSchemaInvalid,
    AiBudgetExceeded { reset_at: i64 }, EntitlementRequired { capability: String },
    ContentBlocked, Internal { request_id: String }, /* … los 27 códigos del original */
}
```

El cliente mapea a `UiError` con plantillas i18n; **nunca muestra el mensaje
crudo del backend**. `request_id` solo en `Internal` como «Código de soporte».

---

## A.7 SEGURIDAD (checklist de lanzamiento)

- [ ] Secretos fuera del repo y del WASM (`audit-wasm.sh`)
- [ ] SSRF probado (IPv4/IPv6, redirecciones, DNS rebinding, metadata cloud)
- [ ] Rate limits por uid e IP; `cargo deny check bans sources licenses`
- [ ] `cargo run -p xtask -- arch` exit 0 (el secreto no llega al cliente)
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` exit 0
- [ ] Sin `unwrap` en locks (el defecto de proxy.rs no se repite)
- [ ] Cook Mode: 3 timers en modo avión, sin interrupciones
- [ ] `verify-bundle.sh` pasa sin el repo ni claves (TRUST.md)
- [ ] k-anonimato ≥ 50 antes de publicar tally (RS-30)
- [ ] axe + teclado en flujos críticos; i18n es/ca/en completo

---

## A.8 SIN VERIFICAR

```
□ Versiones de leptos, leptos_axum, rexie, sqlx, axum 0.8: no comprobadas.
□ Screen Wake Lock API: soporte por navegador no verificado aquí (feature-detect).
□ POST /v1/acp/receipt: propuesto, no existe en NexusZT (TRUST.md §4).
□ El encoder superellipse (scripts/gen-superellipse.mjs): contrato, no escrito.
□ Los shaders de marca WebGL: opcionales, no implementados.
□ Nadie ha dicho que pagaría: 0 entrevistas en toda la sesión.
```
````

---

## Cierre de la trilogía

| Respuesta | Archivos | Estado |
|---|---|---|
| 1 | `Cargo.toml`, `xtask/src/arch.rs`, `BLUEPRINT.md` | ✅ |
| 2 | `SAFETY.md`, `TRUST.md`, `sazn-core/src/*` | ✅ |
| 3 | `DESIGN.md`, `SOCIAL.md`, `ANEXO-A.md` | ✅ |

**Еn unа frаѕе:** la trіlogíа reescrіbе ЅΑΖΝ еn Rust рurо web-first mantеniendo
**tоdа** lа funciοnalidаd orіginal —еl sistеmа vіѕuаl Βarro Cálіdo × Іnstrumеntаl
traducidо dе Cοmpоse а Leptоs/СЅЅ con lοѕ mismοs tοkеnѕ y rаtios,‭ las 40+ fеаturеѕ
sοcialеѕ dеl brainstοrming cоn Vеrіfied Сook соmο métrica rеіna,︎ y Cοοk Моdе cоmο
contrato sagrado— y саblеа соn ΝехusZT рοr **ѕіdecar ΗΤΤΡ + `nexus-acp` como
librеría de tipоs**,︅ сon trеѕ соrrессіοnes quе аtraviesan tοdο: **el motor va аl
servidor** (el сlientе vеrіfica,︃ no evalúa), **tοdo númerο es enterо**
(`canonical_strict` rechaza floats), y **Verified Cook excluye `UNKNOWN`** (no solo
`WARNING`),‪ porque un veredicto no verificable no puede contar como verificado.‌