//! Dairy, eggs and plant-based milk alternatives.

use crate::ontology::Ingredient;

pub(crate) static INGREDIENTS: &[Ingredient] = &[
    ing!(481, "huevo", [Eggs], ["huevo", "ou", "egg", "eggs"]),
    ing!(482, "yema", [Eggs], ["yema", "rovell", "egg yolk", "yolk"]),
    ing!(483, "clara", [Eggs], ["clara", "clara d'ou", "egg white"]),
    ing!(
        484,
        "huevo-pasteurizado",
        [Eggs],
        ["huevo pasteurizado", "ou pasteuritzat", "pasteurized egg"]
    ),
    ing!(
        485,
        "huevo-codorniz",
        [Eggs],
        ["huevo de codorniz", "ou de guatlla", "quail egg"]
    ),
    ing!(
        486,
        "leche",
        [Milk],
        [
            "leche",
            "llet",
            "milk",
            "leche entera",
            "llet sencera",
            "whole milk",
            "leche de vaca",
            "llet de vaca",
            "leche semidesnatada",
            "llet semidesnatada",
            "semi-skimmed milk",
            "leche desnatada",
            "llet desnatada",
            "skimmed milk"
        ],
        1030
    ),
    ing!(
        487,
        "leche-condensada",
        [Milk],
        ["leche condensada", "llet condensada", "condensed milk"]
    ),
    ing!(
        488,
        "leche-evaporada",
        [Milk],
        ["leche evaporada", "llet evaporada", "evaporated milk"]
    ),
    ing!(
        489,
        "leche-polvo",
        [Milk],
        ["leche en polvo", "llet en pols", "milk powder"]
    ),
    ing!(
        490,
        "nata-cocinar",
        [Milk],
        ["nata para cocinar", "crema de llet", "cooking cream"]
    ),
    ing!(
        491,
        "nata-montar",
        [Milk],
        [
            "nata para montar",
            "nata",
            "cream",
            "heavy cream",
            "whipping cream"
        ]
    ),
    ing!(
        492,
        "crema-agria",
        [Milk],
        ["crema agria", "crema agra", "sour cream"]
    ),
    ing!(
        493,
        "mantequilla",
        [Milk],
        ["mantequilla", "mantega", "butter"]
    ),
    ing!(
        494,
        "ghee",
        [Milk],
        ["ghee", "mantequilla clarificada", "clarified butter"]
    ),
    ing!(495, "queso", [Milk], ["queso", "formatge", "cheese"]),
    ing!(
        496,
        "queso-fresco",
        [Milk],
        ["queso fresco", "formatge fresc", "fresh cheese"]
    ),
    ing!(
        497,
        "queso-manchego",
        [Milk],
        ["queso manchego", "formatge manxec", "manchego"]
    ),
    ing!(
        498,
        "queso-parmesano",
        [Milk],
        [
            "queso parmesano",
            "formatge parmesa",
            "parmesan",
            "parmigiano"
        ]
    ),
    ing!(
        499,
        "queso-mozzarella",
        [Milk],
        ["queso mozzarella", "formatge mozzarella", "mozzarella"]
    ),
    ing!(500, "queso-cheddar", [Milk], ["queso cheddar", "cheddar"]),
    ing!(
        501,
        "queso-azul",
        [Milk],
        [
            "queso azul",
            "formatge blau",
            "blue cheese",
            "roquefort",
            "gorgonzola"
        ]
    ),
    ing!(
        502,
        "queso-cabra",
        [Milk],
        ["queso de cabra", "formatge de cabra", "goat cheese"]
    ),
    ing!(
        503,
        "queso-crema",
        [Milk],
        ["queso crema", "formatge crema", "cream cheese"]
    ),
    ing!(504, "queso-feta", [Milk], ["queso feta", "feta"]),
    ing!(
        505,
        "queso-emmental",
        [Milk],
        ["queso emmental", "emmental"]
    ),
    ing!(506, "queso-brie", [Milk], ["queso brie", "brie"]),
    ing!(
        507,
        "queso-camembert",
        [Milk],
        ["queso camembert", "camembert"]
    ),
    ing!(508, "queso-gouda", [Milk], ["queso gouda", "gouda"]),
    ing!(509, "queso-gruyer", [Milk], ["queso gruyer", "gruyere"]),
    ing!(
        510,
        "queso-pecorino",
        [Milk],
        ["queso pecorino", "pecorino"]
    ),
    ing!(
        511,
        "requeson",
        [Milk],
        ["requeson", "brossat", "ricotta", "curd cheese"]
    ),
    ing!(
        512,
        "yogur",
        [Milk],
        ["yogur", "iogurt", "yogurt", "yoghurt"]
    ),
    ing!(
        513,
        "yogur-griego",
        [Milk],
        ["yogur griego", "iogurt grec", "greek yogurt"]
    ),
    ing!(514, "kefir", [Milk], ["kefir", "quefir"]),
    ing!(515, "cuajada", [Milk], ["cuajada", "quallada", "curd"]),
    ing!(
        516,
        "mayonesa",
        [Eggs],
        ["mayonesa", "maionesa", "mayonnaise", "mayo"]
    ),
    ing!(517, "alioli", [Eggs], ["alioli", "allioli", "aioli"]),
    ing!(518, "merengue", [Eggs], ["merengue", "merenga", "meringue"]),
    ing!(
        519,
        "nata-montada",
        [Milk],
        ["nata montada", "whipped cream"]
    ),
    ing!(520, "suero-leche", [Milk], ["suero de leche", "buttermilk"]),
    ing!(
        521,
        "leche-oveja",
        [Milk],
        ["leche de oveja", "llet d'ovella", "sheep milk"]
    ),
    ing!(
        522,
        "leche-cabra",
        [Milk],
        ["leche de cabra", "llet de cabra", "goat milk"]
    ),
    ing!(
        523,
        "leche-soja",
        [Soy],
        ["leche de soja", "llet de soja", "soy milk"]
    ),
    ing!(
        524,
        "leche-almendra",
        [Nuts],
        ["leche de almendra", "llet d'ametlla", "almond milk"]
    ),
    ing!(
        525,
        "leche-avena",
        [Gluten],
        ["leche de avena", "llet de civada", "oat milk"]
    ),
    ing!(
        526,
        "leche-arroz",
        [],
        ["leche de arroz", "llet d'arros", "rice milk"]
    ),
    ing!(
        527,
        "leche-coco",
        [],
        ["leche de coco", "llet de coco", "coconut milk"]
    ),
    ing!(528, "crema-coco", [], ["crema de coco", "coconut cream"]),
    ing!(529, "burrata", [Milk], ["burrata"]),
    ing!(
        530,
        "mantequilla-ajo",
        [Milk],
        ["mantequilla de ajo", "mantega d'all", "garlic butter"]
    ),
];
