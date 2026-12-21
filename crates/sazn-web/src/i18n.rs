//! Internationalization for Spanish (default), Catalan and English.
//!
//! Messages are ICU-style templates: `{name}` placeholders and
//! `{count, plural, one {...} other {...}}` plural blocks, where `#` stands
//! for the count inside the chosen branch. Only this subset is implemented;
//! nested plural blocks are not supported.
//!
//! Every user-facing string goes through here (RS-D25): components never
//! hardcode copy.

use leptos::prelude::use_context;

/// UI locale. Spanish is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Locale {
    /// Spanish (default).
    #[default]
    Es,
    /// Catalan.
    Ca,
    /// English.
    En,
}

impl Locale {
    /// Every supported locale, in display order.
    pub const ALL: [Self; 3] = [Self::Es, Self::Ca, Self::En];

    /// Stable ASCII code (`es`, `ca`, `en`) used in URLs and `lang`.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Es => "es",
            Self::Ca => "ca",
            Self::En => "en",
        }
    }

    /// Endonym shown in the language switcher.
    #[must_use]
    pub const fn endonym(self) -> &'static str {
        match self {
            Self::Es => "Español",
            Self::Ca => "Català",
            Self::En => "English",
        }
    }

    /// Parses a code, falling back to Spanish for anything unknown.
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        match code {
            "ca" => Self::Ca,
            "en" => Self::En,
            _ => Self::Es,
        }
    }

    /// Decimal separator used by numeric readouts.
    #[must_use]
    pub const fn decimal_separator(self) -> char {
        match self {
            Self::En => '.',
            Self::Es | Self::Ca => ',',
        }
    }

    /// ICU plural category of `count` for this locale.
    #[must_use]
    pub const fn plural_category(self, count: u32) -> PluralCategory {
        match (self, count) {
            (Self::Es | Self::Ca | Self::En, 1) => PluralCategory::One,
            _ => PluralCategory::Other,
        }
    }
}

/// ICU plural category used by a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PluralCategory {
    /// Exactly one item.
    One,
    /// Everything else.
    Other,
}

impl PluralCategory {
    /// Selector as written inside the ICU message.
    #[must_use]
    pub const fn selector(self) -> &'static str {
        match self {
            Self::One => "one",
            Self::Other => "other",
        }
    }
}

/// Reads the locale from Leptos context, defaulting to Spanish.
#[must_use]
pub fn use_locale() -> Locale {
    use_context::<Locale>().unwrap_or_default()
}

/// Localized template for `key` in the current locale.
#[must_use]
pub fn tr(key: &str) -> &str {
    template(use_locale(), key)
}

/// Localized message with `{name}` placeholders filled from `args`.
#[must_use]
pub fn tr_args(key: &str, args: &[(&str, &str)]) -> String {
    t_args(use_locale(), key, args)
}

/// Localized plural message for `count`.
#[must_use]
pub fn tr_plural(key: &str, count: u32) -> String {
    t_plural(use_locale(), key, count)
}

/// Raw template for `key`, or the key itself when it is missing.
#[must_use]
pub fn template(locale: Locale, key: &str) -> &str {
    catalog(locale)
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .map_or(key, |(_, message)| *message)
}

/// Renders `key` with `{name}` placeholders filled from `args`.
#[must_use]
pub fn t_args(locale: Locale, key: &str, args: &[(&str, &str)]) -> String {
    render(template(locale, key), locale, None, args)
}

/// Renders a `{count, plural, ...}` message for `count`.
#[must_use]
pub fn t_plural(locale: Locale, key: &str, count: u32) -> String {
    render(template(locale, key), locale, Some(count), &[])
}

type Entry = (&'static str, &'static str);

/// Catalog of one locale.
fn catalog(locale: Locale) -> &'static [Entry] {
    match locale {
        Locale::Es => ES,
        Locale::Ca => CA,
        Locale::En => EN,
    }
}

// ---------------------------------------------------------------------------
// Template formatter (ICU subset: simple placeholders + one plural block)
// ---------------------------------------------------------------------------

/// Renders one template.
fn render(template: &str, locale: Locale, count: Option<u32>, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        push_text(&mut out, &rest[..open], count);
        let after = &rest[open + 1..];
        let Some(close) = matching_brace(after) else {
            // Unbalanced braces: keep the remainder verbatim.
            push_text(&mut out, &rest[open..], count);
            return out;
        };
        out.push_str(&expand(&after[..close], locale, count, args));
        rest = &after[close + 1..];
    }
    push_text(&mut out, rest, count);
    out
}

/// Appends literal text, expanding `#` when inside a plural branch.
fn push_text(out: &mut String, text: &str, count: Option<u32>) {
    match count {
        Some(n) => {
            let replacement = n.to_string();
            for character in text.chars() {
                if character == '#' {
                    out.push_str(&replacement);
                } else {
                    out.push(character);
                }
            }
        }
        None => out.push_str(text),
    }
}

/// Index of the `}` matching the placeholder whose body starts at `body`.
fn matching_brace(body: &str) -> Option<usize> {
    let mut depth = 1_u32;
    for (index, character) in body.char_indices() {
        match character {
            '{' => depth = depth.saturating_add(1),
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// Expands one placeholder body (without its outer braces).
fn expand(body: &str, locale: Locale, count: Option<u32>, args: &[(&str, &str)]) -> String {
    let (name, rest) = match body.find(',') {
        Some(index) => (body[..index].trim(), Some(&body[index + 1..])),
        None => (body.trim(), None),
    };
    if let Some(rest) = rest {
        let rest = rest.trim_start();
        if let Some(plural_body) = rest.strip_prefix("plural") {
            let plural_body = plural_body.trim_start().strip_prefix(',').unwrap_or("");
            let n = count.unwrap_or(0);
            let branch = select_branch(plural_body, locale.plural_category(n)).unwrap_or("");
            return render(branch, locale, Some(n), args);
        }
    }
    args.iter()
        .find(|(key, _)| *key == name)
        .map_or_else(|| format!("{{{body}}}"), |(_, value)| (*value).to_string())
}

/// Chooses the plural branch for `category`, falling back to `other`.
fn select_branch(body: &str, category: PluralCategory) -> Option<&str> {
    let mut rest = body;
    let mut fallback = None;
    while let Some(brace) = rest.find('{') {
        let selector = rest[..brace].trim().trim_end_matches(',').trim();
        let after = &rest[brace + 1..];
        let close = matching_brace(after)?;
        let branch = &after[..close];
        if selector == category.selector() {
            return Some(branch);
        }
        if selector == "other" {
            fallback = Some(branch);
        }
        rest = &after[close + 1..];
    }
    fallback
}

// ---------------------------------------------------------------------------
// Catalogs
// ---------------------------------------------------------------------------

const ES: &[Entry] = &[
    ("shell.skip", "Saltar al contenido"),
    ("shell.nav_label", "Navegación principal"),
    ("shell.nav_library", "Biblioteca"),
    ("shell.locale_label", "Idioma"),
    ("shell.theme_label", "Tema"),
    ("shell.footer", "SAZN · Cocina casera verificada. Sin anuncios, sin rastreadores."),
    ("theme.light", "Claro"),
    ("theme.dark", "Oscuro"),
    ("theme.hc", "Alto contraste"),
    ("action.retry", "Reintentar"),
    ("action.back_library", "Volver a la biblioteca"),
    ("action.back_recipe", "Volver a la receta"),
    ("library.title", "Biblioteca"),
    ("library.search_label", "Buscar recetas"),
    ("library.search_placeholder", "Busca por nombre o cocina"),
    ("library.count", "{count, plural, one {# receta} other {# recetas}}"),
    ("library.loading", "Cargando recetas"),
    ("library.empty_title", "Todavía no hay recetas"),
    ("library.empty_body", "Pega un enlace y verás tu primera receta verificada."),
    ("library.empty_action", "Importar un enlace"),
    ("library.no_results_title", "Ninguna receta coincide con «{query}»"),
    (
        "library.no_results_body",
        "La búsqueda ignora tildes y mayúsculas; prueba una palabra más corta.",
    ),
    ("library.error_title", "No se pudo cargar la biblioteca"),
    (
        "library.error_body",
        "Revisa la conexión y reintenta. Tus recetas guardadas siguen en este dispositivo.",
    ),
    ("library.offline_title", "Sin conexión"),
    (
        "library.offline_body",
        "La biblioteca guardada, el Cook Mode y la exportación siguen funcionando. Las importaciones nuevas esperan a la conexión.",
    ),
    ("library.restricted_title", "Límite de importaciones alcanzado"),
    (
        "library.restricted_body",
        "Tus recetas guardadas siguen disponibles. El cupo se reinicia pronto.",
    ),
    ("library.restricted_reset", "El cupo se reinicia: {when}."),
    ("library.restricted_action", "Ver planes"),
    (
        "library.card_cooked",
        "{count, plural, one {Cocinada # vez} other {Cocinada # veces}}",
    ),
    ("library.rating_label", "Valoración media: {rating} sobre 5"),
    ("meta.minutes", "{count} min"),
    (
        "meta.servings",
        "{count, plural, one {# ración} other {# raciones}}",
    ),
    ("difficulty.easy", "Fácil"),
    ("difficulty.medium", "Media"),
    ("difficulty.hard", "Difícil"),
    ("detail.ingredients", "Ingredientes"),
    ("detail.steps", "Pasos"),
    ("detail.servings_label", "Raciones"),
    ("detail.servings_decrease", "Menos raciones"),
    ("detail.servings_increase", "Más raciones"),
    ("detail.cook", "Empezar Cook Mode"),
    ("detail.review", "Escribir una reseña"),
    ("detail.reviews", "Reseñas"),
    (
        "detail.reviews_none",
        "Todavía no hay reseñas. Solo puede reseñar quien ya la cocinó.",
    ),
    ("detail.safety_title", "Seguridad para tu hogar"),
    ("detail.vcr_label", "Cocciones verificadas"),
    ("detail.household_label", "Tu hogar, ahora"),
    (
        "detail.safety_missing",
        "Sin evaluación de seguridad en caché. El veredicto es desconocido hasta que el servidor la evalúe.",
    ),
    (
        "detail.safety_stale",
        "El veredicto en caché tiene más de 7 días: se muestra como desconocido.",
    ),
    (
        "detail.safety_engine_changed",
        "El motor de seguridad cambió: el veredicto en caché se muestra como desconocido.",
    ),
    ("detail.seal", "Verificado por SAZN"),
    (
        "detail.seal_note",
        "Solo con datos verificados y todos los miembros a salvo.",
    ),
    (
        "detail.vcr_note",
        "Cuenta cocciones verificadas; no implica que sea segura para tu hogar.",
    ),
    (
        "detail.vcr_aria",
        "Cocinada {count} veces por otros hogares. Esto no implica que sea segura para el tuyo.",
    ),
    ("detail.empty_title", "Esta receta no está en tu biblioteca"),
    (
        "detail.empty_body",
        "Puede que se haya borrado o que el enlace sea antiguo.",
    ),
    ("detail.error_title", "No se pudo cargar la receta"),
    (
        "detail.error_body",
        "Revisa la conexión y reintenta. La copia guardada sigue disponible sin red.",
    ),
    ("detail.offline_title", "Sin conexión"),
    (
        "detail.offline_body",
        "La receta guardada y su veredicto en caché siguen disponibles. La evaluación nueva espera a la conexión.",
    ),
    ("detail.restricted_title", "Acción limitada en tu plan"),
    (
        "detail.restricted_body",
        "La receta y su seguridad siguen visibles y gratis. Cocinar y exportar nunca se bloquean.",
    ),
    ("household.safe", "Segura para tu hogar"),
    ("household.warning", "No segura para tu hogar"),
    ("household.unknown", "No verificable para tu hogar"),
    (
        "household.members",
        "{safe} de {total} miembros",
    ),
    (
        "household.aria",
        "Evaluada con las restricciones de tu hogar: {status}. {members}.",
    ),
    ("rts.verified", "Datos verificados"),
    ("rts.review", "Datos a revisar"),
    ("rts.incomplete", "Datos incompletos"),
    ("rts.aria", "Confianza en los datos de la receta: {rts}"),
    ("seal.aria", "Sello de verificación del veredicto"),
    ("seal.title", "Sello de verificación"),
    ("seal.receipt", "Recibo"),
    ("seal.copy", "Copiar"),
    ("seal.copy_aria", "Copiar el identificador del recibo"),
    ("seal.evaluated", "Evaluado"),
    ("seal.engine", "Motor"),
    ("seal.position", "Posición"),
    ("seal.anchor", "Anclaje"),
    ("seal.anchored", "Sellado por TSA"),
    ("seal.in_log", "Solo en el registro"),
    (
        "seal.limit",
        "Esto prueba que SAZN emitió este veredicto en esta fecha. No prueba que el veredicto sea correcto.",
    ),
    ("seal.download", "Descargar el paquete de verificación"),
    ("safety.safe_for", "Apta para {alias}"),
    ("safety.warning_for", "No apta para {alias}"),
    ("safety.unknown_for", "Sin verificar para {alias}"),
    (
        "safety.aria_safe",
        "{alias} puede comer esta receta sin riesgo conocido.",
    ),
    (
        "safety.aria_warning",
        "{alias} tiene una alergia. Esta receta lleva {reasons}. No la sirvas tal cual.",
    ),
    (
        "safety.aria_unknown",
        "No se puede verificar esta receta para {alias}. Revisa los ingredientes.",
    ),
    ("safety.reason.allergen_present", "contiene {allergen}"),
    ("safety.reason.may_contain_traces", "puede contener trazas de {allergen}"),
    ("safety.reason.unresolved_ingredient", "ingrediente no reconocido"),
    ("safety.reason.low_confidence", "ingrediente con poca confianza"),
    ("safety.reason.no_ingredients", "sin ingredientes"),
    ("allergen.gluten", "gluten"),
    ("allergen.crustaceans", "crustáceos"),
    ("allergen.eggs", "huevo"),
    ("allergen.fish", "pescado"),
    ("allergen.peanuts", "cacahuete"),
    ("allergen.soy", "soja"),
    ("allergen.milk", "leche"),
    ("allergen.nuts", "frutos de cáscara"),
    ("allergen.celery", "apio"),
    ("allergen.mustard", "mostaza"),
    ("allergen.sesame", "sésamo"),
    ("allergen.sulphites", "sulfitos"),
    ("allergen.lupin", "altramuces"),
    ("allergen.molluscs", "moluscos"),
    ("unit.grams", "g"),
    ("unit.millilitres", "ml"),
    ("unit.tablespoons", "cda"),
    ("unit.pieces", "ud"),
    ("ingredient.scale_unavailable", "No se pudo escalar; se muestra la cantidad original."),
    (
        "ingredient.warning_seasoning",
        "La sazón no escala igual: prueba antes de añadir más.",
    ),
    (
        "ingredient.warning_fixed",
        "Los tiempos de proceso no escalan: mantén el tiempo original.",
    ),
    ("ingredient.warning_pieces", "Las piezas se redondearon a unidades enteras."),
    ("ingredient.warning_unknown", "Revisa esta cantidad al cambiar las raciones."),
    ("step.number", "Paso {number}"),
    ("step.timer", "Temporizador: {time}"),
    ("step.temperature", "Temperatura objetivo: {temp}"),
    ("duration.minutes", "{count} min"),
    ("duration.seconds", "{count} s"),
    ("confidence.label", "Confianza de los datos"),
    ("review.title", "Reseña de {recipe}"),
    ("review.rating_label", "Tu valoración"),
    ("review.rating_stars", "{stars} de 5 estrellas"),
    ("review.text_label", "¿Qué cocinaste y cómo fue?"),
    ("review.text_hint", "Tiempos, sustituciones, sabor…"),
    ("review.submit", "Publicar reseña"),
    ("review.count", "{count, plural, one {# reseña} other {# reseñas}}"),
    ("review.item_rating", "Valoración: {rating} sobre 5"),
    (
        "review.requires_cook",
        "Solo puede reseñar un hogar que ya la cocinó.",
    ),
    (
        "review.local_progress_hint",
        "Cocinaste en este dispositivo: es solo una pista. La reseña depende de tu cocción verificada en el servidor.",
    ),
    ("review.empty_title", "Todavía no hay reseñas"),
    ("review.empty_body", "Sé el primero en cocinarla y contar qué tal."),
    ("review.loading", "Cargando reseñas"),
    ("review.error_title", "No se pudo publicar la reseña"),
    (
        "review.error_body",
        "Tu texto sigue aquí. Reintenta cuando vuelva la conexión.",
    ),
    ("review.offline_title", "Sin conexión"),
    (
        "review.offline_body",
        "Las reseñas necesitan conexión. Tu borrador queda en este dispositivo.",
    ),
    ("review.restricted_title", "Reseñas limitadas en tu plan"),
    (
        "review.restricted_body",
        "Puedes leer todas las reseñas. Publicar se reanuda cuando vuelvas a tener cupo.",
    ),
    ("cook.exit", "Salir"),
    ("cook.loading", "Cargando Cook Mode"),
    ("cook.step_of", "Paso {number} de {total}"),
    ("cook.prev", "Anterior"),
    ("cook.next", "Siguiente"),
    ("cook.text_size", "Tamaño del texto"),
    ("cook.text_size_value", "{size} px"),
    ("cook.checked_progress", "{done} de {total} ingredientes preparados"),
    ("cook.timers", "Temporizadores"),
    ("cook.timers_none", "Esta receta no tiene temporizadores."),
    ("cook.timer_step", "Paso {number}"),
    ("cook.timer_start", "Iniciar"),
    ("cook.timer_pause", "Pausar"),
    ("cook.timer_resume", "Reanudar"),
    ("cook.timer_reset", "Reiniciar"),
    ("cook.timer_aria", "{action}: temporizador del paso {number}"),
    ("cook.timer_reset_aria", "Reiniciar el temporizador del paso {number}"),
    ("cook.timer_finished", "Temporizador del paso {number} terminado"),
    ("cook.safety_aria", "Seguridad durante la cocción: {status}. {reasons}"),
    ("cook.safety_aria_plain", "Seguridad durante la cocción: {status}."),
    (
        "cook.wake_lock_unsupported",
        "Este navegador no puede mantener la pantalla encendida. El Cook Mode sigue funcionando.",
    ),
    (
        "cook.wake_lock_denied",
        "El sistema no permite mantener la pantalla encendida. El Cook Mode sigue funcionando.",
    ),
    ("cook.resume_title", "Tienes una cocción sin terminar"),
    ("cook.resume_action", "Reanudar cocina"),
    ("voice.aria", "Comandos de voz"),
    ("voice.idle", "Micrófono apagado"),
    ("voice.listening", "Escuchando"),
    ("voice.muted", "Voz en pausa"),
    ("voice.mic_start", "Activar el micrófono"),
    ("voice.mic_stop", "Desactivar el micrófono"),
    ("voice.mute", "Silenciar la voz"),
    ("voice.unmute", "Reactivar la voz"),
    ("voice.quick_actions", "Acciones rápidas"),
    ("voice.quick_next", "Siguiente paso"),
    ("voice.quick_prev", "Paso anterior"),
    ("voice.quick_timer", "Temporizador"),
    (
        "voice.transcript_empty",
        "Los comandos locales funcionan sin conexión.",
    ),
    ("voice.feedback.next", "Paso siguiente"),
    ("voice.feedback.previous", "Paso anterior"),
    ("voice.feedback.timer_started", "Temporizador en marcha"),
    ("voice.feedback.timer_paused", "Temporizador en pausa"),
    ("voice.feedback.timer_reset", "Temporizador reiniciado"),
    ("voice.feedback.no_timer", "Este paso no tiene temporizador"),
    ("voice.feedback.boundary", "No hay más pasos en esa dirección"),
    ("voice.feedback.repeat", "Repitiendo el paso"),
    ("voice.feedback.stopped", "Voz en pausa"),
    ("speak.aria", "Lectura en voz alta"),
    ("speak.read", "Leer el paso"),
    ("speak.stop", "Detener la lectura"),
    ("speak.speaking", "Leyendo el paso en voz alta."),
    (
        "speak.unsupported",
        "Este navegador no puede leer en voz alta. El paso sigue en pantalla.",
    ),
    ("auth.signed_out_title", "Inicia sesión para continuar"),
    (
        "auth.signed_out_body",
        "Esta acción necesita tu cuenta. Cocinar, la seguridad y tus recetas guardadas no la necesitan.",
    ),
    ("auth.sign_in", "Iniciar sesión"),
    ("plus.title", "Planes"),
    (
        "plus.subtitle",
        "Tu cuenta, tus recetas y tu cocina. Los planes añaden créditos y funciones; lo esencial nunca se bloquea.",
    ),
    ("plus.free_name", "Gratis"),
    (
        "plus.free_summary",
        "Biblioteca, Cook Mode completo, seguridad alimentaria y exportación.",
    ),
    ("plus.plus_name", "Plus"),
    (
        "plus.plus_summary",
        "Más créditos de IA, voz y las funciones avanzadas que se vayan habilitando.",
    ),
    ("plus.family_name", "Familia"),
    (
        "plus.family_summary",
        "Pensado para varios hogares: plan, compra y despensa compartidos.",
    ),
    ("plus.featured", "Recomendado"),
    (
        "plus.never_paywalled",
        "Cocinar una receta guardada, la seguridad alimentaria y exportar nunca se bloquean.",
    ),
    ("plus.actions_aria", "Suscripción y facturación"),
    ("plus.checkout_monthly", "Suscribirme, mensual"),
    ("plus.checkout_yearly", "Suscribirme, anual"),
    ("plus.portal", "Gestionar mi suscripción"),
    ("plus.price_note", "El precio se muestra en la página de pago."),
    ("plus.continue", "Continuar al pago"),
    ("plus.error", "No se pudo abrir la página de pago. Reintenta."),
];

const CA: &[Entry] = &[
    ("shell.skip", "Salta al contingut"),
    ("shell.nav_label", "Navegació principal"),
    ("shell.nav_library", "Biblioteca"),
    ("shell.locale_label", "Idioma"),
    ("shell.theme_label", "Tema"),
    ("shell.footer", "SAZN · Cuina casolana verificada. Sense anuncis ni rastrejadors."),
    ("theme.light", "Clar"),
    ("theme.dark", "Fosc"),
    ("theme.hc", "Alt contrast"),
    ("action.retry", "Torna-ho a provar"),
    ("action.back_library", "Torna a la biblioteca"),
    ("action.back_recipe", "Torna a la recepta"),
    ("library.title", "Biblioteca"),
    ("library.search_label", "Cerca receptes"),
    ("library.search_placeholder", "Cerca per nom o cuina"),
    ("library.count", "{count, plural, one {# recepta} other {# receptes}}"),
    ("library.loading", "Carregant receptes"),
    ("library.empty_title", "Encara no hi ha receptes"),
    (
        "library.empty_body",
        "Enganxa un enllaç i veuràs la teva primera recepta verificada.",
    ),
    ("library.empty_action", "Importa un enllaç"),
    ("library.no_results_title", "Cap recepta coincideix amb «{query}»"),
    (
        "library.no_results_body",
        "La cerca ignora accents i majúscules; prova una paraula més curta.",
    ),
    ("library.error_title", "No s'ha pogut carregar la biblioteca"),
    (
        "library.error_body",
        "Revisa la connexió i torna-ho a provar. Les receptes desades segueixen en aquest dispositiu.",
    ),
    ("library.offline_title", "Sense connexió"),
    (
        "library.offline_body",
        "La biblioteca desada, el Cook Mode i l'exportació segueixen funcionant. Les importacions noves esperen la connexió.",
    ),
    ("library.restricted_title", "Límit d'importacions assolit"),
    (
        "library.restricted_body",
        "Les teves receptes desades segueixen disponibles. El cupó es reinicia aviat.",
    ),
    ("library.restricted_reset", "El cupó es reinicia: {when}."),
    ("library.restricted_action", "Veure plans"),
    (
        "library.card_cooked",
        "{count, plural, one {Cuinada # cop} other {Cuinada # cops}}",
    ),
    ("library.rating_label", "Valoració mitjana: {rating} sobre 5"),
    ("meta.minutes", "{count} min"),
    (
        "meta.servings",
        "{count, plural, one {# ració} other {# racions}}",
    ),
    ("difficulty.easy", "Fàcil"),
    ("difficulty.medium", "Mitjana"),
    ("difficulty.hard", "Difícil"),
    ("detail.ingredients", "Ingredients"),
    ("detail.steps", "Passos"),
    ("detail.servings_label", "Racions"),
    ("detail.servings_decrease", "Menys racions"),
    ("detail.servings_increase", "Més racions"),
    ("detail.cook", "Comença el Cook Mode"),
    ("detail.review", "Escriu una ressenya"),
    ("detail.reviews", "Ressenyes"),
    (
        "detail.reviews_none",
        "Encara no hi ha ressenyes. Només pot ressenyar qui ja l'ha cuinada.",
    ),
    ("detail.safety_title", "Seguretat per a la teva llar"),
    ("detail.vcr_label", "Cuinades verificades"),
    ("detail.household_label", "La teva llar, ara"),
    (
        "detail.safety_missing",
        "Sense avaluació de seguretat a la memòria cau. El veredicte és desconegut fins que el servidor l'avaluï.",
    ),
    (
        "detail.safety_stale",
        "El veredicte a la memòria cau té més de 7 dies: es mostra com a desconegut.",
    ),
    (
        "detail.safety_engine_changed",
        "El motor de seguretat ha canviat: el veredicte a la memòria cau es mostra com a desconegut.",
    ),
    ("detail.seal", "Verificat per SAZN"),
    (
        "detail.seal_note",
        "Només amb dades verificades i tots els membres a resguard.",
    ),
    (
        "detail.vcr_note",
        "Compta cuinades verificades; no implica que sigui segura per a la teva llar.",
    ),
    (
        "detail.vcr_aria",
        "Cuinada {count} vegades per altres llars. Això no implica que sigui segura per a la teva.",
    ),
    ("detail.empty_title", "Aquesta recepta no és a la teva biblioteca"),
    (
        "detail.empty_body",
        "Pot ser que s'hagi esborrat o que l'enllaç sigui antic.",
    ),
    ("detail.error_title", "No s'ha pogut carregar la recepta"),
    (
        "detail.error_body",
        "Revisa la connexió i torna-ho a provar. La còpia desada segueix disponible sense xarxa.",
    ),
    ("detail.offline_title", "Sense connexió"),
    (
        "detail.offline_body",
        "La recepta desada i el seu veredicte a la memòria cau segueixen disponibles. L'avaluació nova espera la connexió.",
    ),
    ("detail.restricted_title", "Acció limitada al teu pla"),
    (
        "detail.restricted_body",
        "La recepta i la seva seguretat segueixen visibles i gratuïtes. Cuinar i exportar no es bloquegen mai.",
    ),
    ("household.safe", "Segura per a la teva llar"),
    ("household.warning", "No segura per a la teva llar"),
    ("household.unknown", "No verificable per a la teva llar"),
    ("household.members", "{safe} de {total} membres"),
    (
        "household.aria",
        "Avaluada amb les restriccions de la teva llar: {status}. {members}.",
    ),
    ("rts.verified", "Dades verificades"),
    ("rts.review", "Dades a revisar"),
    ("rts.incomplete", "Dades incompletes"),
    ("rts.aria", "Confiança en les dades de la recepta: {rts}"),
    ("seal.aria", "Segell de verificació del veredicte"),
    ("seal.title", "Segell de verificació"),
    ("seal.receipt", "Rebut"),
    ("seal.copy", "Copia"),
    ("seal.copy_aria", "Copia l'identificador del rebut"),
    ("seal.evaluated", "Avaluat"),
    ("seal.engine", "Motor"),
    ("seal.position", "Posició"),
    ("seal.anchor", "Ancoratge"),
    ("seal.anchored", "Segellat per TSA"),
    ("seal.in_log", "Només al registre"),
    (
        "seal.limit",
        "Això prova que SAZN va emetre aquest veredicte en aquesta data. No prova que el veredicte sigui correcte.",
    ),
    ("seal.download", "Descarrega el paquet de verificació"),
    ("safety.safe_for", "Apta per a {alias}"),
    ("safety.warning_for", "No apta per a {alias}"),
    ("safety.unknown_for", "Sense verificar per a {alias}"),
    (
        "safety.aria_safe",
        "{alias} pot menjar aquesta recepta sense risc conegut.",
    ),
    (
        "safety.aria_warning",
        "{alias} té una al·lèrgia. Aquesta recepta porta {reasons}. No la serveixis tal com és.",
    ),
    (
        "safety.aria_unknown",
        "No es pot verificar aquesta recepta per a {alias}. Revisa els ingredients.",
    ),
    ("safety.reason.allergen_present", "conté {allergen}"),
    ("safety.reason.may_contain_traces", "pot contenir traces de {allergen}"),
    ("safety.reason.unresolved_ingredient", "ingredient no reconegut"),
    ("safety.reason.low_confidence", "ingredient amb poca confiança"),
    ("safety.reason.no_ingredients", "sense ingredients"),
    ("allergen.gluten", "gluten"),
    ("allergen.crustaceans", "crustacis"),
    ("allergen.eggs", "ou"),
    ("allergen.fish", "peix"),
    ("allergen.peanuts", "cacauet"),
    ("allergen.soy", "soja"),
    ("allergen.milk", "llet"),
    ("allergen.nuts", "fruits de closca"),
    ("allergen.celery", "api"),
    ("allergen.mustard", "mostassa"),
    ("allergen.sesame", "sèsam"),
    ("allergen.sulphites", "sulfits"),
    ("allergen.lupin", "altramussos"),
    ("allergen.molluscs", "mol·luscs"),
    ("unit.grams", "g"),
    ("unit.millilitres", "ml"),
    ("unit.tablespoons", "cullerada"),
    ("unit.pieces", "ut"),
    (
        "ingredient.scale_unavailable",
        "No s'ha pogut escalar; es mostra la quantitat original.",
    ),
    (
        "ingredient.warning_seasoning",
        "L'amanyment no escala igual: prova abans d'afegir-ne més.",
    ),
    (
        "ingredient.warning_fixed",
        "Els temps de procés no escalen: mantén el temps original.",
    ),
    (
        "ingredient.warning_pieces",
        "Les peces s'han arrodonit a unitats senceres.",
    ),
    (
        "ingredient.warning_unknown",
        "Revisa aquesta quantitat en canviar les racions.",
    ),
    ("step.number", "Pas {number}"),
    ("step.timer", "Temporitzador: {time}"),
    ("step.temperature", "Temperatura objectiu: {temp}"),
    ("duration.minutes", "{count} min"),
    ("duration.seconds", "{count} s"),
    ("confidence.label", "Confiança de les dades"),
    ("review.title", "Ressenya de {recipe}"),
    ("review.rating_label", "La teva valoració"),
    ("review.rating_stars", "{stars} de 5 estrelles"),
    ("review.text_label", "Què vas cuinar i com va anar?"),
    ("review.text_hint", "Temps, substitucions, sabor…"),
    ("review.submit", "Publica la ressenya"),
    ("review.count", "{count, plural, one {# ressenya} other {# ressenyes}}"),
    ("review.item_rating", "Valoració: {rating} sobre 5"),
    (
        "review.requires_cook",
        "Només pot ressenyar una llar que ja l'ha cuinada.",
    ),
    (
        "review.local_progress_hint",
        "Has cuinat en aquest dispositiu: és només una pista. La ressenya depèn de la teva cocció verificada al servidor.",
    ),
    ("review.empty_title", "Encara no hi ha ressenyes"),
    (
        "review.empty_body",
        "Sigues el primer a cuinar-la i explicar com va anar.",
    ),
    ("review.loading", "Carregant ressenyes"),
    ("review.error_title", "No s'ha pogut publicar la ressenya"),
    (
        "review.error_body",
        "El teu text segueix aquí. Torna-ho a provar quan torni la connexió.",
    ),
    ("review.offline_title", "Sense connexió"),
    (
        "review.offline_body",
        "Les ressenyes necessiten connexió. El teu esborrany queda en aquest dispositiu.",
    ),
    ("review.restricted_title", "Ressenyes limitades al teu pla"),
    (
        "review.restricted_body",
        "Pots llegir totes les ressenyes. Publicar es reprèn quan tornis a tenir cupó.",
    ),
    ("cook.exit", "Sortir"),
    ("cook.loading", "Carregant el Cook Mode"),
    ("cook.step_of", "Pas {number} de {total}"),
    ("cook.prev", "Anterior"),
    ("cook.next", "Següent"),
    ("cook.text_size", "Mida del text"),
    ("cook.text_size_value", "{size} px"),
    ("cook.checked_progress", "{done} de {total} ingredients preparats"),
    ("cook.timers", "Temporitzadors"),
    ("cook.timers_none", "Aquesta recepta no té temporitzadors."),
    ("cook.timer_step", "Pas {number}"),
    ("cook.timer_start", "Iniciar"),
    ("cook.timer_pause", "Pausar"),
    ("cook.timer_resume", "Reprendre"),
    ("cook.timer_reset", "Reiniciar"),
    ("cook.timer_aria", "{action}: temporitzador del pas {number}"),
    (
        "cook.timer_reset_aria",
        "Reiniciar el temporitzador del pas {number}",
    ),
    ("cook.timer_finished", "Temporitzador del pas {number} acabat"),
    ("cook.safety_aria", "Seguretat durant la cocció: {status}. {reasons}"),
    ("cook.safety_aria_plain", "Seguretat durant la cocció: {status}."),
    (
        "cook.wake_lock_unsupported",
        "Aquest navegador no pot mantenir la pantalla encesa. El Cook Mode segueix funcionant.",
    ),
    (
        "cook.wake_lock_denied",
        "El sistema no permet mantenir la pantalla encesa. El Cook Mode segueix funcionant.",
    ),
    ("cook.resume_title", "Tens una cocció sense acabar"),
    ("cook.resume_action", "Reprendre la cocció"),
    ("voice.aria", "Comandaments de veu"),
    ("voice.idle", "Micròfon apagat"),
    ("voice.listening", "Escoltant"),
    ("voice.muted", "Veu en pausa"),
    ("voice.mic_start", "Activar el micròfon"),
    ("voice.mic_stop", "Desactivar el micròfon"),
    ("voice.mute", "Silenciar la veu"),
    ("voice.unmute", "Reactivar la veu"),
    ("voice.quick_actions", "Accions ràpides"),
    ("voice.quick_next", "Pas següent"),
    ("voice.quick_prev", "Pas anterior"),
    ("voice.quick_timer", "Temporitzador"),
    (
        "voice.transcript_empty",
        "Els comandaments locals funcionen sense connexió.",
    ),
    ("voice.feedback.next", "Pas següent"),
    ("voice.feedback.previous", "Pas anterior"),
    ("voice.feedback.timer_started", "Temporitzador en marxa"),
    ("voice.feedback.timer_paused", "Temporitzador en pausa"),
    ("voice.feedback.timer_reset", "Temporitzador reiniciat"),
    ("voice.feedback.no_timer", "Aquest pas no té temporitzador"),
    ("voice.feedback.boundary", "No hi ha més passos en aquesta direcció"),
    ("voice.feedback.repeat", "Repetint el pas"),
    ("voice.feedback.stopped", "Veu en pausa"),
    ("speak.aria", "Lectura en veu alta"),
    ("speak.read", "Llegeix el pas"),
    ("speak.stop", "Atura la lectura"),
    ("speak.speaking", "Llegint el pas en veu alta."),
    (
        "speak.unsupported",
        "Aquest navegador no pot llegir en veu alta. El pas segueix a la pantalla.",
    ),
    ("auth.signed_out_title", "Inicia sessió per continuar"),
    (
        "auth.signed_out_body",
        "Aquesta acció necessita el teu compte. Cuinar, la seguretat i les teves receptes desades no el necessiten.",
    ),
    ("auth.sign_in", "Inicia sessió"),
    ("plus.title", "Plans"),
    (
        "plus.subtitle",
        "El teu compte, les teves receptes i la teva cuina. Els plans afegeixen crèdits i funcions; l'essencial no es bloqueja mai.",
    ),
    ("plus.free_name", "Gratuït"),
    (
        "plus.free_summary",
        "Biblioteca, Cook Mode complet, seguretat alimentària i exportació.",
    ),
    ("plus.plus_name", "Plus"),
    (
        "plus.plus_summary",
        "Més crèdits d'IA, veu i les funcions avançades que es vagin habilitant.",
    ),
    ("plus.family_name", "Família"),
    (
        "plus.family_summary",
        "Pensat per a diverses llars: pla, compra i rebost compartits.",
    ),
    ("plus.featured", "Recomanat"),
    (
        "plus.never_paywalled",
        "Cuinar una recepta desada, la seguretat alimentària i exportar no es bloquegen mai.",
    ),
    ("plus.actions_aria", "Subscripció i facturació"),
    ("plus.checkout_monthly", "Subscripció mensual"),
    ("plus.checkout_yearly", "Subscripció anual"),
    ("plus.portal", "Gestiona la meva subscripció"),
    ("plus.price_note", "El preu es mostra a la pàgina de pagament."),
    ("plus.continue", "Continua al pagament"),
    ("plus.error", "No s'ha pogut obrir la pàgina de pagament. Torna-ho a provar."),
];

const EN: &[Entry] = &[
    ("shell.skip", "Skip to content"),
    ("shell.nav_label", "Main navigation"),
    ("shell.nav_library", "Library"),
    ("shell.locale_label", "Language"),
    ("shell.theme_label", "Theme"),
    ("shell.footer", "SAZN · Verified home cooking. No ads, no trackers."),
    ("theme.light", "Light"),
    ("theme.dark", "Dark"),
    ("theme.hc", "High contrast"),
    ("action.retry", "Retry"),
    ("action.back_library", "Back to library"),
    ("action.back_recipe", "Back to the recipe"),
    ("library.title", "Library"),
    ("library.search_label", "Search recipes"),
    ("library.search_placeholder", "Search by name or cuisine"),
    ("library.count", "{count, plural, one {# recipe} other {# recipes}}"),
    ("library.loading", "Loading recipes"),
    ("library.empty_title", "No recipes yet"),
    (
        "library.empty_body",
        "Paste a link and you will see your first verified recipe.",
    ),
    ("library.empty_action", "Import a link"),
    ("library.no_results_title", "No recipe matches “{query}”"),
    (
        "library.no_results_body",
        "Search ignores accents and case; try a shorter word.",
    ),
    ("library.error_title", "The library could not load"),
    (
        "library.error_body",
        "Check your connection and try again. Saved recipes stay on this device.",
    ),
    ("library.offline_title", "You are offline"),
    (
        "library.offline_body",
        "Your saved library, Cook Mode and export keep working. New imports wait for the connection.",
    ),
    ("library.restricted_title", "You reached today's import limit"),
    (
        "library.restricted_body",
        "Your saved recipes stay available. The quota resets soon.",
    ),
    ("library.restricted_reset", "The quota resets: {when}."),
    ("library.restricted_action", "See plans"),
    (
        "library.card_cooked",
        "{count, plural, one {Cooked # time} other {Cooked # times}}",
    ),
    ("library.rating_label", "Average rating: {rating} out of 5"),
    ("meta.minutes", "{count} min"),
    (
        "meta.servings",
        "{count, plural, one {# serving} other {# servings}}",
    ),
    ("difficulty.easy", "Easy"),
    ("difficulty.medium", "Medium"),
    ("difficulty.hard", "Hard"),
    ("detail.ingredients", "Ingredients"),
    ("detail.steps", "Steps"),
    ("detail.servings_label", "Servings"),
    ("detail.servings_decrease", "Fewer servings"),
    ("detail.servings_increase", "More servings"),
    ("detail.cook", "Start Cook Mode"),
    ("detail.review", "Write a review"),
    ("detail.reviews", "Reviews"),
    (
        "detail.reviews_none",
        "No reviews yet. Only a household that cooked it can review.",
    ),
    ("detail.safety_title", "Safety for your household"),
    ("detail.vcr_label", "Verified cooks"),
    ("detail.household_label", "Your household, now"),
    (
        "detail.safety_missing",
        "No cached safety evaluation. The verdict is unknown until the server evaluates it.",
    ),
    (
        "detail.safety_stale",
        "The cached verdict is older than 7 days: shown as unknown.",
    ),
    (
        "detail.safety_engine_changed",
        "The safety engine changed: the cached verdict is shown as unknown.",
    ),
    ("detail.seal", "Verified by SAZN"),
    (
        "detail.seal_note",
        "Only with verified data and every member safe.",
    ),
    (
        "detail.vcr_note",
        "Counts verified cooks; it does not mean it is safe for your household.",
    ),
    (
        "detail.vcr_aria",
        "Cooked {count} times by other households. This does not mean it is safe for yours.",
    ),
    ("detail.empty_title", "This recipe is not in your library"),
    (
        "detail.empty_body",
        "It may have been deleted, or the link may be old.",
    ),
    ("detail.error_title", "The recipe could not load"),
    (
        "detail.error_body",
        "Check your connection and try again. The saved copy stays available offline.",
    ),
    ("detail.offline_title", "You are offline"),
    (
        "detail.offline_body",
        "The saved recipe and its cached verdict stay available. A new evaluation waits for the connection.",
    ),
    ("detail.restricted_title", "Action limited on your plan"),
    (
        "detail.restricted_body",
        "The recipe and its safety stay visible and free. Cooking and export are never blocked.",
    ),
    ("household.safe", "Safe for your household"),
    ("household.warning", "Not safe for your household"),
    ("household.unknown", "Not verifiable for your household"),
    ("household.members", "{safe} of {total} members"),
    (
        "household.aria",
        "Evaluated with your household's restrictions: {status}. {members}.",
    ),
    ("rts.verified", "Verified data"),
    ("rts.review", "Data to review"),
    ("rts.incomplete", "Incomplete data"),
    ("rts.aria", "Recipe data confidence: {rts}"),
    ("seal.aria", "Verdict verification seal"),
    ("seal.title", "Verification seal"),
    ("seal.receipt", "Receipt"),
    ("seal.copy", "Copy"),
    ("seal.copy_aria", "Copy the receipt id"),
    ("seal.evaluated", "Evaluated"),
    ("seal.engine", "Engine"),
    ("seal.position", "Position"),
    ("seal.anchor", "Anchoring"),
    ("seal.anchored", "TSA-sealed"),
    ("seal.in_log", "In-log only"),
    (
        "seal.limit",
        "This proves SAZN issued this verdict on this date. It does not prove the verdict is correct.",
    ),
    ("seal.download", "Download the verification bundle"),
    ("safety.safe_for", "Safe for {alias}"),
    ("safety.warning_for", "Not safe for {alias}"),
    ("safety.unknown_for", "Unverified for {alias}"),
    (
        "safety.aria_safe",
        "{alias} can eat this recipe with no known risk.",
    ),
    (
        "safety.aria_warning",
        "{alias} has an allergy. This recipe contains {reasons}. Do not serve it as-is.",
    ),
    (
        "safety.aria_unknown",
        "This recipe cannot be verified for {alias}. Check the ingredients.",
    ),
    ("safety.reason.allergen_present", "contains {allergen}"),
    ("safety.reason.may_contain_traces", "may contain traces of {allergen}"),
    ("safety.reason.unresolved_ingredient", "unrecognized ingredient"),
    ("safety.reason.low_confidence", "low-confidence ingredient"),
    ("safety.reason.no_ingredients", "no ingredients listed"),
    ("allergen.gluten", "gluten"),
    ("allergen.crustaceans", "crustaceans"),
    ("allergen.eggs", "egg"),
    ("allergen.fish", "fish"),
    ("allergen.peanuts", "peanuts"),
    ("allergen.soy", "soy"),
    ("allergen.milk", "milk"),
    ("allergen.nuts", "tree nuts"),
    ("allergen.celery", "celery"),
    ("allergen.mustard", "mustard"),
    ("allergen.sesame", "sesame"),
    ("allergen.sulphites", "sulphites"),
    ("allergen.lupin", "lupin"),
    ("allergen.molluscs", "molluscs"),
    ("unit.grams", "g"),
    ("unit.millilitres", "ml"),
    ("unit.tablespoons", "tbsp"),
    ("unit.pieces", "pc"),
    (
        "ingredient.scale_unavailable",
        "Could not scale; showing the original amount.",
    ),
    (
        "ingredient.warning_seasoning",
        "Seasoning does not scale linearly: taste before adding more.",
    ),
    (
        "ingredient.warning_fixed",
        "Process times do not scale: keep the original timing.",
    ),
    (
        "ingredient.warning_pieces",
        "Piece counts were rounded to whole pieces.",
    ),
    (
        "ingredient.warning_unknown",
        "Check this amount when servings change.",
    ),
    ("step.number", "Step {number}"),
    ("step.timer", "Timer: {time}"),
    ("step.temperature", "Target temperature: {temp}"),
    ("duration.minutes", "{count} min"),
    ("duration.seconds", "{count} s"),
    ("confidence.label", "Data confidence"),
    ("review.title", "Review of {recipe}"),
    ("review.rating_label", "Your rating"),
    ("review.rating_stars", "{stars} out of 5 stars"),
    ("review.text_label", "What did you cook, and how did it go?"),
    ("review.text_hint", "Timing, substitutions, taste…"),
    ("review.submit", "Publish review"),
    ("review.count", "{count, plural, one {# review} other {# reviews}}"),
    ("review.item_rating", "Rating: {rating} out of 5"),
    (
        "review.requires_cook",
        "Only a household that cooked it can review.",
    ),
    (
        "review.local_progress_hint",
        "You cooked on this device: that is only a hint. Reviewing depends on your verified cook on the server.",
    ),
    ("review.empty_title", "No reviews yet"),
    ("review.empty_body", "Be the first to cook it and tell how it went."),
    ("review.loading", "Loading reviews"),
    ("review.error_title", "The review could not be published"),
    (
        "review.error_body",
        "Your text is still here. Retry when the connection is back.",
    ),
    ("review.offline_title", "You are offline"),
    (
        "review.offline_body",
        "Reviews need a connection. Your draft stays on this device.",
    ),
    ("review.restricted_title", "Reviews are limited on your plan"),
    (
        "review.restricted_body",
        "You can read every review. Publishing resumes when you have quota again.",
    ),
    ("cook.exit", "Exit"),
    ("cook.loading", "Loading Cook Mode"),
    ("cook.step_of", "Step {number} of {total}"),
    ("cook.prev", "Previous"),
    ("cook.next", "Next"),
    ("cook.text_size", "Text size"),
    ("cook.text_size_value", "{size} px"),
    ("cook.checked_progress", "{done} of {total} ingredients ready"),
    ("cook.timers", "Timers"),
    ("cook.timers_none", "This recipe has no timers."),
    ("cook.timer_step", "Step {number}"),
    ("cook.timer_start", "Start"),
    ("cook.timer_pause", "Pause"),
    ("cook.timer_resume", "Resume"),
    ("cook.timer_reset", "Reset"),
    ("cook.timer_aria", "{action}: step {number} timer"),
    ("cook.timer_reset_aria", "Reset the step {number} timer"),
    ("cook.timer_finished", "Step {number} timer finished"),
    ("cook.safety_aria", "Safety while cooking: {status}. {reasons}"),
    ("cook.safety_aria_plain", "Safety while cooking: {status}."),
    (
        "cook.wake_lock_unsupported",
        "This browser cannot keep the screen awake. Cook Mode keeps working.",
    ),
    (
        "cook.wake_lock_denied",
        "The system does not allow keeping the screen awake. Cook Mode keeps working.",
    ),
    ("cook.resume_title", "You have an unfinished cook"),
    ("cook.resume_action", "Resume cooking"),
    ("voice.aria", "Voice commands"),
    ("voice.idle", "Microphone off"),
    ("voice.listening", "Listening"),
    ("voice.muted", "Voice paused"),
    ("voice.mic_start", "Turn the microphone on"),
    ("voice.mic_stop", "Turn the microphone off"),
    ("voice.mute", "Mute voice"),
    ("voice.unmute", "Unmute voice"),
    ("voice.quick_actions", "Quick actions"),
    ("voice.quick_next", "Next step"),
    ("voice.quick_prev", "Previous step"),
    ("voice.quick_timer", "Timer"),
    ("voice.transcript_empty", "Local commands work offline."),
    ("voice.feedback.next", "Next step"),
    ("voice.feedback.previous", "Previous step"),
    ("voice.feedback.timer_started", "Timer running"),
    ("voice.feedback.timer_paused", "Timer paused"),
    ("voice.feedback.timer_reset", "Timer reset"),
    ("voice.feedback.no_timer", "This step has no timer"),
    ("voice.feedback.boundary", "No more steps in that direction"),
    ("voice.feedback.repeat", "Repeating the step"),
    ("voice.feedback.stopped", "Voice paused"),
    ("speak.aria", "Read aloud"),
    ("speak.read", "Read step aloud"),
    ("speak.stop", "Stop reading"),
    ("speak.speaking", "Reading the step aloud."),
    (
        "speak.unsupported",
        "This browser cannot read aloud. The step stays on screen.",
    ),
    ("auth.signed_out_title", "Sign in to continue"),
    (
        "auth.signed_out_body",
        "This action needs your account. Cooking, safety and your saved recipes do not.",
    ),
    ("auth.sign_in", "Sign in"),
    ("plus.title", "Plans"),
    (
        "plus.subtitle",
        "Your account, your recipes and your kitchen. Plans add credits and features; the essentials are never blocked.",
    ),
    ("plus.free_name", "Free"),
    (
        "plus.free_summary",
        "Library, full Cook Mode, food safety and export.",
    ),
    ("plus.plus_name", "Plus"),
    (
        "plus.plus_summary",
        "More AI credits, voice, and the advanced features as they roll out.",
    ),
    ("plus.family_name", "Family"),
    (
        "plus.family_summary",
        "Made for several households: shared plan, shopping and pantry.",
    ),
    ("plus.featured", "Recommended"),
    (
        "plus.never_paywalled",
        "Cooking a saved recipe, food safety and export are never blocked.",
    ),
    ("plus.actions_aria", "Subscription and billing"),
    ("plus.checkout_monthly", "Subscribe, monthly"),
    ("plus.checkout_yearly", "Subscribe, yearly"),
    ("plus.portal", "Manage my subscription"),
    ("plus.price_note", "The price is shown on the payment page."),
    ("plus.continue", "Continue to payment"),
    ("plus.error", "The payment page could not open. Try again."),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{catalog, t_args, t_plural, template, Locale, PluralCategory, CA, EN, ES};

    #[test]
    fn every_locale_has_the_same_keys_and_no_duplicates() {
        let keys = |entries: &[(&'static str, &'static str)]| {
            let mut set = BTreeSet::new();
            for (key, value) in entries {
                assert_ne!(*key, "");
                assert_ne!(*value, "", "empty message for {key}");
                assert!(set.insert(*key), "duplicate key {key}");
            }
            set
        };
        let es = keys(ES);
        assert_eq!(es, keys(CA), "ca catalog diverges from es");
        assert_eq!(es, keys(EN), "en catalog diverges from es");
    }

    #[test]
    fn locale_codes_round_trip() {
        for locale in Locale::ALL {
            assert_eq!(Locale::from_code(locale.code()), locale);
        }
        assert_eq!(Locale::from_code("fr"), Locale::Es);
        assert_eq!(Locale::default(), Locale::Es);
    }

    #[test]
    fn locale_list_matches_client_config() {
        let codes: Vec<&str> = Locale::ALL.iter().map(|locale| locale.code()).collect();
        assert_eq!(codes, sazn_client::config::LOCALES);
        assert_eq!(
            Locale::default().code(),
            sazn_client::config::DEFAULT_LOCALE
        );
    }

    #[test]
    fn plural_categories_follow_count() {
        for locale in Locale::ALL {
            assert_eq!(locale.plural_category(0), PluralCategory::Other);
            assert_eq!(locale.plural_category(1), PluralCategory::One);
            assert_eq!(locale.plural_category(2), PluralCategory::Other);
            assert_eq!(locale.plural_category(11), PluralCategory::Other);
            assert_eq!(locale.plural_category(21), PluralCategory::Other);
        }
    }

    #[test]
    fn plural_messages_render_in_three_languages() {
        assert_eq!(t_plural(Locale::Es, "library.count", 1), "1 receta");
        assert_eq!(t_plural(Locale::Es, "library.count", 3), "3 recetas");
        assert_eq!(t_plural(Locale::Ca, "library.count", 1), "1 recepta");
        assert_eq!(t_plural(Locale::Ca, "library.count", 3), "3 receptes");
        assert_eq!(t_plural(Locale::En, "library.count", 1), "1 recipe");
        assert_eq!(t_plural(Locale::En, "library.count", 3), "3 recipes");
    }

    #[test]
    fn simple_placeholders_render() {
        assert_eq!(
            t_args(Locale::Es, "safety.safe_for", &[("alias", "Ana")]),
            "Apta para Ana"
        );
        assert_eq!(
            t_args(Locale::Ca, "safety.safe_for", &[("alias", "Ana")]),
            "Apta per a Ana"
        );
        assert_eq!(
            t_args(Locale::En, "safety.safe_for", &[("alias", "Ana")]),
            "Safe for Ana"
        );
    }

    #[test]
    fn missing_keys_and_arguments_stay_visible() {
        assert_eq!(template(Locale::Es, "no.such.key"), "no.such.key");
        assert_eq!(
            t_args(Locale::Es, "safety.safe_for", &[]),
            "Apta para {alias}"
        );
    }

    #[test]
    fn unbalanced_braces_are_kept_verbatim() {
        assert_eq!(t_args(Locale::Es, "no.such.key", &[]), "no.such.key");
        assert!(template(Locale::En, "library.count").contains("plural"));
    }

    #[test]
    fn catalogs_cover_the_three_locales() {
        for locale in Locale::ALL {
            let entries = catalog(locale);
            assert!(
                entries.iter().any(|(key, _)| *key == "shell.skip"),
                "{locale:?} is missing the shell strings"
            );
        }
    }
}
