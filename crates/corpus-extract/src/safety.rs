//! Conservative food-safety rules (contract §17) over normalized recipes.
//!
//! The corpus never emits a definitive verdict: it computes conservative
//! facts (allergen bitfield, minimum internal temperature, risk vectors,
//! vulnerable-group flags) that `sazn-server` turns into its own verdict.
//! F5 marks everything `CAUTION` on purpose.

use crate::types::{NormalizedRecipe, RiskVectors, SafetyVerdict, VulnerableRisk};

/// Allergen bit layout (big-14 + watched extras), shared by every payload.
pub const ALLERGEN_BITS: &[(&str, u32)] = &[
    ("gluten", 1 << 0),
    ("crustaceos", 1 << 1),
    ("huevos", 1 << 2),
    ("pescado", 1 << 3),
    ("cacahuetes", 1 << 4),
    ("soja", 1 << 5),
    ("lacteos", 1 << 6),
    ("frutos_cascara", 1 << 7),
    ("apio", 1 << 8),
    ("mostaza", 1 << 9),
    ("sesamo", 1 << 10),
    ("sulfitos", 1 << 11),
    ("altramuces", 1 << 12),
    ("moluscos", 1 << 13),
    ("trigo_sarraceno", 1 << 14),
    ("sulfitos_alta_concentracion", 1 << 15),
    ("lactosa", 1 << 16),
];

/// Allergen lexicon (Spanish/English plus regional variants).
pub const ALLERGEN_LEXICON: &[(&str, &[&str])] = &[
    (
        "gluten",
        &[
            "trigo",
            "harina",
            "pan",
            "pasta",
            "fideo",
            "cuscus",
            "cuscús",
            "cebada",
            "centeno",
            "avena",
            "bulgur",
            "wheat",
            "flour",
            "bread",
            "noodle",
            "couscous",
            "barley",
            "rye",
            "oats",
            "panko",
            "seitan",
            "tortilla de trigo",
        ],
    ),
    (
        "crustaceos",
        &[
            "gamba",
            "langostino",
            "langosta",
            "cangrejo",
            "marisco",
            "shrimp",
            "prawn",
            "crab",
            "lobster",
            "krill",
        ],
    ),
    (
        "huevos",
        &["huevo", "yema", "clara", "egg", "oeuf", "uovo", "ovo"],
    ),
    (
        "pescado",
        &[
            "pescado",
            "atun",
            "atún",
            "salmon",
            "salmón",
            "bacalao",
            "anchoa",
            "sardina",
            "fish",
            "tuna",
            "cod",
            "anchovy",
            "fish sauce",
            "nam pla",
            "mam",
            "mắm",
        ],
    ),
    (
        "cacahuetes",
        &[
            "cacahuete",
            "mani",
            "maní",
            "cacahuate",
            "peanut",
            "groundnut",
            "arachide",
        ],
    ),
    (
        "soja",
        &[
            "soja",
            "soya",
            "tofu",
            "tempeh",
            "edamame",
            "miso",
            "tamari",
            "soy sauce",
            "soybean",
            "kecap",
            "gochujang",
            "doenjang",
        ],
    ),
    (
        "lacteos",
        &[
            "leche",
            "mantequilla",
            "queso",
            "crema",
            "yogur",
            "nata",
            "milk",
            "butter",
            "cheese",
            "cream",
            "yogurt",
            "ghee",
            "paneer",
            "mascarpone",
            "ricotta",
        ],
    ),
    (
        "frutos_cascara",
        &[
            "almendra",
            "nuez",
            "avellana",
            "anacardo",
            "pistacho",
            "pacana",
            "almond",
            "walnut",
            "hazelnut",
            "cashew",
            "pistachio",
            "pecan",
            "peanut butter",
        ],
    ),
    (
        "sesamo",
        &[
            "sesamo",
            "sésamo",
            "ajonjoli",
            "ajonjolí",
            "tahini",
            "tahina",
            "sesame",
            "benne",
        ],
    ),
    ("apio", &["apio", "celery", "celeriac"]),
    ("mostaza", &["mostaza", "mustard"]),
    (
        "sulfitos",
        &[
            "vino", "vinagre", "sulfito", "wine", "vinegar", "sulphite", "sulfite",
        ],
    ),
    (
        "moluscos",
        &[
            "mejillon",
            "mejillón",
            "almeja",
            "ostra",
            "calamar",
            "pulpo",
            "mussel",
            "clam",
            "oyster",
            "squid",
            "octopus",
        ],
    ),
];

/// Protein keyword groups and their minimum internal temperature.
///
/// The most demanding temperature of all matches wins (conservative).
pub const PROTEIN_TEMP: &[(&[&str], i32, &str)] = &[
    (
        &[
            "pollo", "ave", "pavo", "chicken", "turkey", "poultry", "duck", "pato", "gallina",
        ],
        74,
        "USDA FSIS",
    ),
    (
        &[
            "carne picada",
            "picado",
            "minced",
            "ground beef",
            "kefta",
            "kufta",
            "bobotie",
            "larb",
        ],
        71,
        "USDA FSIS",
    ),
    (
        &[
            "cerdo", "pork", "jamon", "jamón", "ham", "cordero", "lamb", "ternera", "beef",
            "steak", "asado",
        ],
        63,
        "USDA FSIS",
    ),
    (
        &[
            "pescado", "fish", "salmon", "salmón", "bacalao", "cod", "marisco", "seafood",
        ],
        63,
        "USDA FSIS",
    ),
    (&["huevo", "egg"], 71, "USDA FSIS"),
];

/// Bit of one allergen name.
#[must_use]
pub fn allergen_bit(name: &str) -> Option<u32> {
    let wanted = name.trim().to_lowercase();
    ALLERGEN_BITS
        .iter()
        .find(|(key, _)| *key == wanted.as_str())
        .map(|(_, bit)| *bit)
}

/// Allergen bitfield from canonical names.
#[must_use]
pub fn allergen_mask(names: &[String]) -> u32 {
    names
        .iter()
        .filter_map(|name| allergen_bit(name))
        .fold(0_u32, |acc, bit| acc | bit)
}

/// Allergen names detected in ingredient lines.
#[must_use]
pub fn allergens_from(ingredients: &[String]) -> Vec<String> {
    let text = ingredients.join(" ").to_lowercase();
    ALLERGEN_LEXICON
        .iter()
        .filter(|(_, keys)| keys.iter().any(|key| text.contains(key)))
        .map(|(name, _)| (*name).to_string())
        .collect()
}

/// Minimum internal temperature and authority for a protein set.
///
/// Returns the highest temperature among all matched groups.
#[must_use]
pub fn protein_temp(ingredients: &[String]) -> Option<(i32, &'static str)> {
    let text = ingredients.join(" ").to_lowercase();
    PROTEIN_TEMP
        .iter()
        .filter(|(keys, _, _)| keys.iter().any(|key| text.contains(key)))
        .map(|(_, temp, source)| (*temp, *source))
        .max_by_key(|(temp, _)| *temp)
}

/// Risk vectors detected from ingredients and steps.
#[must_use]
pub fn risk_vectors(ingredients: &[String], steps: &str) -> RiskVectors {
    let ing = ingredients.join(" ").to_lowercase();
    let step = steps.to_lowercase();
    RiskVectors {
        huevo_crudo: (ing.contains("huevo") || ing.contains("egg"))
            && (step.contains("crudo") || step.contains("raw")),
        harina_cruda: (ing.contains("harina") || ing.contains("flour"))
            && (step.contains("crudo") || step.contains("raw")),
        pescado_crudo: (ing.contains("pescado")
            || ing.contains("salmón")
            || ing.contains("salmon")
            || ing.contains("atún")
            || ing.contains("atun")
            || ing.contains("sashimi"))
            && (step.contains("crudo") || step.contains("raw") || step.contains("marinado")),
        queso_no_pasteurizado: ing.contains("queso fresco")
            || ing.contains("queso de pueblo")
            || step.contains("no pasteurizado"),
        brotes_crudos: ing.contains("brotes") || ing.contains("sprouts"),
        arroz_cocido_riesgo_bacillus: ing.contains("arroz") || ing.contains("rice"),
        aceite_infusionado_riesgo_botulismo: step.contains("aceite de")
            && (step.contains("ajo") || step.contains("hierba")),
        conservas_caseras_riesgo_botulismo: step.contains("conserva")
            || step.contains("encurtir")
            || step.contains("esterilizar")
            || step.contains("enlatar"),
        carne_picada_mal_donada: (ing.contains("carne picada") || ing.contains("minced"))
            && (step.contains("poco hecho") || step.contains("rare")),
        miel_menores_12_meses: ing.contains("miel") || ing.contains("honey"),
        mercurio_pescado_grandes: ing.contains("atún")
            || ing.contains("tuna")
            || ing.contains("pez espada")
            || ing.contains("swordfish"),
        alcohol_en_preparaciones_infantiles: ing.contains("vino")
            || ing.contains("cerveza")
            || ing.contains("ron")
            || ing.contains("vino")
            || ing.contains("mirin")
            || ing.contains("sake"),
    }
}

/// Literal flags of the risk vectors that are active.
#[must_use]
pub fn risk_flags(vectors: &RiskVectors) -> Vec<String> {
    let mut flags = Vec::new();
    let mut push = |active: bool, name: &str| {
        if active {
            flags.push(name.to_string());
        }
    };
    push(vectors.huevo_crudo, "huevo_crudo");
    push(vectors.harina_cruda, "harina_cruda");
    push(vectors.pescado_crudo, "pescado_crudo");
    push(vectors.queso_no_pasteurizado, "queso_no_pasteurizado");
    push(vectors.brotes_crudos, "brotes_crudos");
    push(
        vectors.arroz_cocido_riesgo_bacillus,
        "arroz_cocido_riesgo_bacillus",
    );
    push(
        vectors.aceite_infusionado_riesgo_botulismo,
        "aceite_infusionado_riesgo_botulismo",
    );
    push(
        vectors.conservas_caseras_riesgo_botulismo,
        "conservas_caseras_riesgo_botulismo",
    );
    push(vectors.carne_picada_mal_donada, "carne_picada_mal_donada");
    push(vectors.miel_menores_12_meses, "miel_menores_12_meses");
    push(vectors.mercurio_pescado_grandes, "mercurio_pescado_grandes");
    push(
        vectors.alcohol_en_preparaciones_infantiles,
        "alcohol_en_preparaciones_infantiles",
    );
    flags
}

/// Vulnerable-group bitfield: bit 0 pregnancy, 1 immunocompromised,
/// 2 children, 3 older adults.
#[must_use]
pub fn vulnerable_bitfield(vectors: &RiskVectors) -> u32 {
    let raw = vectors.huevo_crudo || vectors.pescado_crudo || vectors.queso_no_pasteurizado;
    let mut bits = 0_u32;
    if raw {
        bits |= 1 | 2;
    }
    if vectors.miel_menores_12_meses
        || vectors.huevo_crudo
        || vectors.alcohol_en_preparaciones_infantiles
    {
        bits |= 4;
    }
    if raw {
        bits |= 8;
    }
    bits
}

/// Per-group risk text derived from the vectors.
#[must_use]
pub fn vulnerable_risk(vectors: &RiskVectors) -> VulnerableRisk {
    let high = vectors.huevo_crudo || vectors.pescado_crudo || vectors.queso_no_pasteurizado;
    VulnerableRisk {
        embarazo: if high { "alto" } else { "medio" }.to_string(),
        inmunodeprimidos: if high { "alto" } else { "medio" }.to_string(),
        ninos: if vectors.miel_menores_12_meses || vectors.huevo_crudo {
            "alto"
        } else {
            "medio"
        }
        .to_string(),
        adultos_mayores: if high { "alto" } else { "medio" }.to_string(),
    }
}

/// CCP bitfield from the steps: bit 0 cooking, 1 cooling, 2 cross
/// contamination, 3 preservation.
#[must_use]
pub fn ccp_bitfield(recipe: &NormalizedRecipe) -> u32 {
    let mut bits = 0_u32;
    for step in &recipe.pasos {
        let Some(ccp) = &step.punto_critico_seguridad else {
            continue;
        };
        if !ccp.ccp {
            continue;
        }
        bits |= match ccp.tipo_ccp.as_str() {
            "coccion" => 1,
            "enfriamiento" => 2,
            "contaminacion_cruzada" => 4,
            "conservacion" => 8,
            _ => 0,
        };
    }
    bits
}

/// Conservative preliminary verdict of F5: always `CAUTION`.
///
/// A corpus record can never be declared `SAFE`: the definitive verdict is
/// computed server-side from these facts.
#[must_use]
pub const fn preliminary_verdict() -> SafetyVerdict {
    SafetyVerdict::Caution
}

#[cfg(test)]
mod tests {
    use super::{
        allergen_bit, allergen_mask, allergens_from, protein_temp, risk_flags, risk_vectors,
        vulnerable_bitfield,
    };

    #[test]
    fn bit_layout_matches_the_payload_contract() {
        assert_eq!(allergen_bit("gluten"), Some(1));
        assert_eq!(allergen_bit("huevos"), Some(4));
        assert_eq!(allergen_bit("frutos_cascara"), Some(128));
        assert_eq!(allergen_bit("sesamo"), Some(1024));
        assert_eq!(allergen_bit("lactosa"), Some(1 << 16));
        assert_eq!(allergen_bit("nope"), None);
    }

    #[test]
    fn detects_allergens_from_lines() {
        let ingredients = vec![
            "200 g de harina de trigo".to_string(),
            "2 huevos".to_string(),
        ];
        let found = allergens_from(&ingredients);
        assert!(found.contains(&"gluten".to_string()));
        assert!(found.contains(&"huevos".to_string()));
        assert_eq!(allergen_mask(&found), 1 | 4);
    }

    #[test]
    fn chicken_temperature_wins_over_beef() {
        let ingredients = vec!["pollo".to_string(), "ternera".to_string()];
        assert_eq!(protein_temp(&ingredients), Some((74, "USDA FSIS")));
        assert_eq!(protein_temp(&[]), None);
    }

    #[test]
    fn raw_egg_flags_vulnerable_groups() {
        let vectors = risk_vectors(&["huevo".to_string()], "batir el huevo crudo");
        assert!(vectors.huevo_crudo);
        let flags = risk_flags(&vectors);
        assert!(flags.contains(&"huevo_crudo".to_string()));
        assert_ne!(vulnerable_bitfield(&vectors) & 1, 0);
    }
}
